"""
Intentionally vulnerable example: SQL Injection.

This file is for testing `scan_opengrep` (with `scan_file=true`) and `suggest_fix`.

DO NOT COPY INTO PRODUCTION.
"""

import sqlite3


def find_user_by_name_vulnerable(db_path: str, user_input: str):
    conn = sqlite3.connect(db_path)
    cur = conn.cursor()

    # Vulnerability: user_input is concatenated into SQL directly.
    query = f"SELECT id, name, email FROM users WHERE name = '{user_input}'"
    cur.execute(query)

    row = cur.fetchone()
    conn.close()
    return row


if __name__ == "__main__":
    # Example payload:
    #   alice' OR '1'='1
    # This can bypass intended filtering and dump arbitrary rows.
    print(find_user_by_name_vulnerable("app.db", "alice"))
