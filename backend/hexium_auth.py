#!/usr/bin/env python3
"""Hexium client account backend.

Small JSON API over SQLite: sign in, sign up with an invite link, and owner
invite management. Only the Python standard library is used.

Run:
    python3 hexium_auth.py serve
    python3 hexium_auth.py create-owner <username>
    python3 hexium_auth.py reset-password <username>
"""

import argparse
import getpass
import hashlib
import hmac
import html
import json
import os
import re
import secrets
import sqlite3
import sys
import threading
import time
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

DB_PATH = os.environ.get("HEXIUM_AUTH_DB", os.path.join(os.path.dirname(os.path.abspath(__file__)), "data.db"))
PUBLIC_URL = os.environ.get("HEXIUM_AUTH_PUBLIC_URL", "https://hexium-auth.132.145.26.29.sslip.io").rstrip("/")
HOST = os.environ.get("HEXIUM_AUTH_HOST", "127.0.0.1")
PORT = int(os.environ.get("HEXIUM_AUTH_PORT", "8790"))

TOKEN_DAYS = 30
SCRYPT_N = 2**14
SCRYPT_R = 8
SCRYPT_P = 1
USERNAME_RE = re.compile(r"^[A-Za-z0-9_.-]{3,24}$")
MAX_BODY = 16 * 1024

LOCK = threading.Lock()
# username+ip -> [failed count, first failure time]
FAILURES = {}


@contextmanager
def database():
    connection = sqlite3.connect(DB_PATH, timeout=10)
    connection.row_factory = sqlite3.Row
    connection.execute("PRAGMA foreign_keys = ON")
    try:
        yield connection
        connection.commit()
    except BaseException:
        connection.rollback()
        raise
    finally:
        connection.close()


def init_db():
    directory = os.path.dirname(DB_PATH)
    if directory:
        os.makedirs(directory, exist_ok=True)
    with database() as connection:
        connection.executescript(
            """
            PRAGMA journal_mode = WAL;
            CREATE TABLE IF NOT EXISTS users (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                username TEXT NOT NULL,
                username_lower TEXT NOT NULL UNIQUE,
                password_hash TEXT NOT NULL,
                role TEXT NOT NULL DEFAULT 'user',
                invite_id INTEGER,
                created_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS invites (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                code TEXT NOT NULL UNIQUE,
                created_by INTEGER NOT NULL REFERENCES users(id),
                created_at INTEGER NOT NULL,
                used_by INTEGER REFERENCES users(id),
                used_at INTEGER,
                revoked_at INTEGER
            );
            CREATE TABLE IF NOT EXISTS tokens (
                token_hash TEXT PRIMARY KEY,
                user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
                created_at INTEGER NOT NULL,
                expires_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS tokens_user ON tokens(user_id);
            CREATE INDEX IF NOT EXISTS invites_code ON invites(code);
            """
        )


def hash_password(password: str) -> str:
    salt = secrets.token_bytes(16)
    digest = hashlib.scrypt(password.encode("utf-8"), salt=salt, n=SCRYPT_N, r=SCRYPT_R, p=SCRYPT_P, dklen=32)
    return "scrypt${}${}${}${}${}".format(
        SCRYPT_N, SCRYPT_R, SCRYPT_P, salt.hex(), digest.hex()
    )


def verify_password(password: str, stored: str) -> bool:
    try:
        scheme, n, r, p, salt_hex, digest_hex = stored.split("$")
        if scheme != "scrypt":
            return False
        digest = hashlib.scrypt(
            password.encode("utf-8"),
            salt=bytes.fromhex(salt_hex),
            n=int(n),
            r=int(r),
            p=int(p),
            dklen=len(digest_hex) // 2,
        )
        return hmac.compare_digest(digest.hex(), digest_hex)
    except (ValueError, TypeError):
        return False


def hash_token(token: str) -> str:
    return hashlib.sha256(token.encode("utf-8")).hexdigest()


def normalize_invite_code(raw: str) -> str:
    value = raw.strip()
    if "/invite/" in value:
        value = value.split("/invite/", 1)[1]
    for separator in ("?", "#"):
        if separator in value:
            value = value.split(separator, 1)[0]
    return value.strip().strip("/")


def public_invite(invite):
    return {
        "id": invite["id"],
        "code": invite["code"],
        "link": "{}/invite/{}".format(PUBLIC_URL, invite["code"]),
        "created_at": invite["created_at"],
        "used_at": invite["used_at"],
        "used_by": invite["used_by_username"],
        "revoked_at": invite["revoked_at"],
    }


def public_user(user):
    return {
        "id": user["id"],
        "username": user["username"],
        "role": user["role"],
        "created_at": user["created_at"],
    }


def issue_token(connection, user_id: int) -> str:
    token = secrets.token_urlsafe(32)
    now = int(time.time())
    connection.execute(
        "INSERT INTO tokens (token_hash, user_id, created_at, expires_at) VALUES (?, ?, ?, ?)",
        (hash_token(token), user_id, now, now + TOKEN_DAYS * 86400),
    )
    return token


def create_invite(connection, owner_id: int):
    code = secrets.token_urlsafe(18)
    now = int(time.time())
    cursor = connection.execute(
        "INSERT INTO invites (code, created_by, created_at) VALUES (?, ?, ?)",
        (code, owner_id, now),
    )
    row = connection.execute(
        "SELECT i.*, u.username AS used_by_username FROM invites i LEFT JOIN users u ON u.id = i.used_by WHERE i.id = ?",
        (cursor.lastrowid,),
    ).fetchone()
    return public_invite(row)


def verify_owner(connection, user_id: int):
    return connection.execute("SELECT * FROM users WHERE id = ?", (user_id,)).fetchone()


class ApiError(Exception):
    def __init__(self, status, message):
        super().__init__(message)
        self.status = status
        self.message = message


class Handler(BaseHTTPRequestHandler):
    server_version = "hexium-auth"
    protocol_version = "HTTP/1.1"

    def log_message(self, fmt, *args):
        sys.stderr.write("%s - %s\n" % (self.address_string(), fmt % args))

    # -- helpers ------------------------------------------------------------
    def client_ip(self):
        forwarded = self.headers.get("X-Forwarded-For", "")
        if forwarded:
            return forwarded.split(",", 1)[0].strip()
        return self.client_address[0]

    def send_json(self, status, payload):
        body = json.dumps(payload, separators=(",", ":")).encode("utf-8")
        self.send_response(status)
        self.send_header("Content-Type", "application/json; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.send_header("X-Content-Type-Options", "nosniff")
        self.end_headers()
        self.wfile.write(body)

    def send_html(self, status, page):
        body = page.encode("utf-8")
        self.send_response(status)
        self.send_header("Content-Type", "text/html; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.send_header("X-Content-Type-Options", "nosniff")
        self.send_header("Content-Security-Policy", "default-src 'none'; style-src 'unsafe-inline'")
        self.end_headers()
        self.wfile.write(body)

    def read_json(self):
        try:
            length = int(self.headers.get("Content-Length", "0"))
        except ValueError:
            raise ApiError(400, "Invalid request.")
        if length < 0 or length > MAX_BODY:
            raise ApiError(413, "Request is too large.")
        raw = self.rfile.read(length) if length else b"{}"
        try:
            data = json.loads(raw.decode("utf-8"))
        except (UnicodeDecodeError, json.JSONDecodeError):
            raise ApiError(400, "Invalid JSON.")
        if not isinstance(data, dict):
            raise ApiError(400, "Invalid JSON.")
        return data

    def bearer_user(self, connection):
        header = self.headers.get("Authorization", "")
        if not header.startswith("Bearer "):
            raise ApiError(401, "Sign in first.")
        token = header[7:].strip()
        if not token:
            raise ApiError(401, "Sign in first.")
        row = connection.execute(
            """
            SELECT u.*, t.expires_at
            FROM tokens t JOIN users u ON u.id = t.user_id
            WHERE t.token_hash = ?
            """,
            (hash_token(token),),
        ).fetchone()
        if row is None or row["expires_at"] <= int(time.time()):
            raise ApiError(401, "Your account session expired. Sign in again.")
        return row

    # -- routes -------------------------------------------------------------
    def do_GET(self):
        path = self.path.split("?", 1)[0]
        try:
            if path == "/health":
                self.send_json(200, {"ok": True})
                return
            if path.startswith("/invite/"):
                self.invite_page(path[len("/invite/"):])
                return
            if path == "/api/auth/me":
                with LOCK, database() as connection:
                    user = self.bearer_user(connection)
                    self.send_json(200, {"user": public_user(user)})
                return
            if path == "/api/invites":
                with LOCK, database() as connection:
                    user = self.bearer_user(connection)
                    if user["role"] != "owner":
                        raise ApiError(403, "Only the owner can see invites.")
                    rows = connection.execute(
                        """
                        SELECT i.*, u.username AS used_by_username
                        FROM invites i LEFT JOIN users u ON u.id = i.used_by
                        ORDER BY i.id DESC
                        """
                    ).fetchall()
                    self.send_json(200, {"invites": [public_invite(row) for row in rows]})
                return
            raise ApiError(404, "Not found.")
        except ApiError as error:
            self.send_json(error.status, {"error": error.message})
        except Exception:
            self.log_error("unhandled GET error: %r", sys.exc_info()[1])
            self.send_json(500, {"error": "Server error."})

    def do_POST(self):
        path = self.path.split("?", 1)[0]
        try:
            data = self.read_json()
            if path == "/api/auth/register":
                self.register(data)
                return
            if path == "/api/auth/login":
                self.login(data)
                return
            if path == "/api/auth/logout":
                self.logout()
                return
            if path == "/api/invites":
                with LOCK, database() as connection:
                    user = self.bearer_user(connection)
                    if user["role"] != "owner":
                        raise ApiError(403, "Only the owner can create invites.")
                    invite = create_invite(connection, user["id"])
                    self.send_json(201, {"invite": invite})
                return
            raise ApiError(404, "Not found.")
        except ApiError as error:
            self.send_json(error.status, {"error": error.message})
        except Exception:
            self.log_error("unhandled POST error: %r", sys.exc_info()[1])
            self.send_json(500, {"error": "Server error."})

    def do_DELETE(self):
        path = self.path.split("?", 1)[0]
        try:
            match = re.fullmatch(r"/api/invites/(\d+)", path)
            if not match:
                raise ApiError(404, "Not found.")
            invite_id = int(match.group(1))
            with LOCK, database() as connection:
                user = self.bearer_user(connection)
                if user["role"] != "owner":
                    raise ApiError(403, "Only the owner can revoke invites.")
                row = connection.execute("SELECT * FROM invites WHERE id = ?", (invite_id,)).fetchone()
                if row is None:
                    raise ApiError(404, "Invite not found.")
                if row["used_at"] is not None:
                    raise ApiError(409, "This invite was already used.")
                if row["revoked_at"] is None:
                    connection.execute(
                        "UPDATE invites SET revoked_at = ? WHERE id = ?",
                        (int(time.time()), invite_id),
                    )
                self.send_json(200, {"ok": True})
        except ApiError as error:
            self.send_json(error.status, {"error": error.message})
        except Exception:
            self.log_error("unhandled DELETE error: %r", sys.exc_info()[1])
            self.send_json(500, {"error": "Server error."})

    def invite_page(self, raw_code):
        code = normalize_invite_code(html.unescape(raw_code))
        valid = False
        status_text = "This invite link is not valid."
        with LOCK, database() as connection:
            row = connection.execute("SELECT * FROM invites WHERE code = ?", (code,)).fetchone()
            if row is not None:
                if row["revoked_at"] is not None:
                    status_text = "This invite link was revoked."
                elif row["used_at"] is not None:
                    status_text = "This invite link was already used."
                else:
                    valid = True
                    status_text = "This invite link is ready to use."
        if valid:
            body = (
                "<p>{}</p><p>Open the Hexium client, choose Sign up, and paste this "
                "invite link in the invite field.</p><p class=\"code\">{}</p>"
            ).format(html.escape(status_text), html.escape(code))
        else:
            body = "<p>{}</p>".format(html.escape(status_text))
        self.send_html(
            200 if valid else 404,
            "<!doctype html><html><head><meta charset=\"utf-8\"><meta name=\"viewport\" "
            "content=\"width=device-width, initial-scale=1\"><title>Hexium invite</title>"
            "<style>body{margin:0;min-height:100vh;display:grid;place-items:center;"
            "background:#0e0f11;color:#ecedef;font:15px system-ui,sans-serif;text-align:center}"
            "main{max-width:34rem;padding:2rem}p{margin:.6rem 0;color:#b9bec6}"
            ".code{font:600 1.1rem ui-monospace,monospace;color:#ff7a59;word-break:break-all}"
            "</style></head><body><main><h1>Hexium invite</h1>"
            + body
            + "</main></body></html>",
        )

    def register(self, data):
        username = str(data.get("username", "")).strip()
        password = str(data.get("password", ""))
        invite_code = normalize_invite_code(str(data.get("invite_code", "")))
        if not USERNAME_RE.fullmatch(username):
            raise ApiError(400, "Username must be 3 to 24 letters, numbers, dots, dashes or underscores.")
        if len(password) < 8 or len(password) > 128:
            raise ApiError(400, "Password must be 8 to 128 characters.")
        if not invite_code:
            raise ApiError(400, "An invite link or code is required.")

        password_hash = hash_password(password)
        with LOCK, database() as connection:
            connection.execute("BEGIN IMMEDIATE")
            invite = connection.execute("SELECT * FROM invites WHERE code = ?", (invite_code,)).fetchone()
            if invite is None:
                raise ApiError(400, "This invite code is not valid.")
            if invite["revoked_at"] is not None:
                raise ApiError(400, "This invite link was revoked.")
            if invite["used_at"] is not None:
                raise ApiError(409, "This invite link was already used.")
            existing = connection.execute(
                "SELECT id FROM users WHERE username_lower = ?", (username.lower(),)
            ).fetchone()
            if existing is not None:
                raise ApiError(409, "That username is taken.")
            now = int(time.time())
            cursor = connection.execute(
                "INSERT INTO users (username, username_lower, password_hash, role, invite_id, created_at) "
                "VALUES (?, ?, ?, 'user', ?, ?)",
                (username, username.lower(), password_hash, invite["id"], now),
            )
            user_id = cursor.lastrowid
            connection.execute(
                "UPDATE invites SET used_by = ?, used_at = ? WHERE id = ? AND used_at IS NULL",
                (user_id, now, invite["id"]),
            )
            token = issue_token(connection, user_id)
            user = connection.execute("SELECT * FROM users WHERE id = ?", (user_id,)).fetchone()
        self.send_json(201, {"token": token, "user": public_user(user)})

    def login(self, data):
        username = str(data.get("username", "")).strip()
        password = str(data.get("password", ""))
        key = (username.lower(), self.client_ip())
        now = time.time()
        with LOCK:
            failed, first = FAILURES.get(key, [0, now])
            if now - first > 600:
                failed, first = 0, now
            if failed >= 10:
                raise ApiError(429, "Too many sign-in attempts. Wait a few minutes and try again.")
            with database() as connection:
                user = connection.execute(
                    "SELECT * FROM users WHERE username_lower = ?", (username.lower(),)
                ).fetchone()
                if user is None or not verify_password(password, user["password_hash"]):
                    FAILURES[key] = [failed + 1, first]
                    raise ApiError(401, "Wrong username or password.")
                FAILURES.pop(key, None)
                token = issue_token(connection, user["id"])
        self.send_json(200, {"token": token, "user": public_user(user)})

    def logout(self):
        header = self.headers.get("Authorization", "")
        if not header.startswith("Bearer "):
            raise ApiError(401, "Sign in first.")
        token = header[7:].strip()
        if token:
            with LOCK, database() as connection:
                connection.execute("DELETE FROM tokens WHERE token_hash = ?", (hash_token(token),))
        self.send_json(200, {"ok": True})


def serve():
    init_db()
    server = ThreadingHTTPServer((HOST, PORT), Handler)
    sys.stderr.write("hexium-auth listening on %s:%d\n" % (HOST, PORT))
    server.serve_forever()


def create_owner(username):
    username = username.strip()
    if not USERNAME_RE.fullmatch(username):
        sys.exit("Username must be 3 to 24 letters, numbers, dots, dashes or underscores.")
    password = getpass.getpass("Owner password: ")
    confirm = getpass.getpass("Repeat password: ")
    if password != confirm:
        sys.exit("Passwords do not match.")
    if len(password) < 8 or len(password) > 128:
        sys.exit("Password must be 8 to 128 characters.")
    init_db()
    with LOCK, database() as connection:
        existing = connection.execute(
            "SELECT id FROM users WHERE username_lower = ?", (username.lower(),)
        ).fetchone()
        if existing is not None:
            sys.exit("That username is taken.")
        connection.execute(
            "INSERT INTO users (username, username_lower, password_hash, role, created_at) "
            "VALUES (?, ?, ?, 'owner', ?)",
            (username, username.lower(), hash_password(password), int(time.time())),
        )
    print("Owner account '{}' created.".format(username))


def reset_password(username):
    username = username.strip()
    password = getpass.getpass("New password: ")
    confirm = getpass.getpass("Repeat password: ")
    if password != confirm:
        sys.exit("Passwords do not match.")
    if len(password) < 8 or len(password) > 128:
        sys.exit("Password must be 8 to 128 characters.")
    init_db()
    with LOCK, database() as connection:
        user = connection.execute(
            "SELECT id FROM users WHERE username_lower = ?", (username.lower(),)
        ).fetchone()
        if user is None:
            sys.exit("No such user.")
        connection.execute(
            "UPDATE users SET password_hash = ? WHERE id = ?", (hash_password(password), user["id"])
        )
        connection.execute("DELETE FROM tokens WHERE user_id = ?", (user["id"],))
    print("Password changed for '{}'. Existing sessions were signed out.".format(username))


def main():
    parser = argparse.ArgumentParser(description="Hexium client account backend")
    commands = parser.add_subparsers(dest="command")
    commands.add_parser("serve", help="run the API server")
    owner = commands.add_parser("create-owner", help="create the owner account")
    owner.add_argument("username")
    reset = commands.add_parser("reset-password", help="change a user's password and sign them out")
    reset.add_argument("username")
    arguments = parser.parse_args()
    if arguments.command == "serve":
        serve()
    elif arguments.command == "create-owner":
        create_owner(arguments.username)
    elif arguments.command == "reset-password":
        reset_password(arguments.username)
    else:
        parser.print_help()
        sys.exit(1)


if __name__ == "__main__":
    main()
