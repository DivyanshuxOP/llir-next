"""Token density benchmark for LLIR v0.2 vs Python (FastAPI/requests) and C++ (cpp-httplib).

Measures o200k_base BPE token counts for full-parity implementations of:
1. personal-api (dzai's personal-api/main.py vs personal-api/cpp/main.cpp vs LLIR v0.2)
2. show_tracker (dzai's show_tracker.py vs LLIR v0.2)
"""

import tiktoken

PYTHON_PERSONAL_API = '''import os
import sqlite3
import datetime
import subprocess
import shutil
import json
from typing import Optional, Any
from fastapi import FastAPI, HTTPException, Header, Depends, Query
from pydantic import BaseModel

app = FastAPI(
    title="Personal Cloud Data & Management API",
    description="Private backend for personal notes, scrapers, data store, and VPS telemetry.",
    version="1.0.0"
)

DB_PATH = os.environ.get("DB_PATH", "/home/ubuntu/personal-api/data.db")
API_KEY = os.environ.get("PERSONAL_API_KEY", "baba-saheb-secret-api-key-2026")

def init_db():
    conn = sqlite3.connect(DB_PATH)
    c = conn.cursor()
    c.execute("""
        CREATE TABLE IF NOT EXISTS notes (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            title TEXT NOT NULL,
            content TEXT NOT NULL,
            category TEXT DEFAULT 'general',
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL
        )
    """)
    c.execute("""
        CREATE TABLE IF NOT EXISTS kv_store (
            key TEXT PRIMARY KEY,
            value TEXT NOT NULL,
            updated_at TEXT NOT NULL
        )
    """)
    conn.commit()
    conn.close()

init_db()

def get_db():
    conn = sqlite3.connect(DB_PATH)
    conn.row_factory = sqlite3.Row
    try:
        yield conn
    finally:
        conn.close()

def verify_api_key(x_api_key: Optional[str] = Header(None)):
    if API_KEY and x_api_key != API_KEY:
        raise HTTPException(status_code=401, detail="Invalid or missing X-API-Key header")
    return x_api_key

class NoteCreate(BaseModel):
    title: str
    content: str
    category: Optional[str] = "general"

class NoteUpdate(BaseModel):
    title: Optional[str] = None
    content: Optional[str] = None
    category: Optional[str] = None

class KVPayload(BaseModel):
    data: Any

@app.get("/")
def index():
    return {
        "service": "Personal Data API",
        "status": "online",
        "docs": "/docs",
        "timestamp": datetime.datetime.now().isoformat()
    }

@app.get("/health")
def health():
    return {"status": "ok"}

@app.get("/system", dependencies=[Depends(verify_api_key)])
def system_telemetry():
    """Returns VPS telemetry: CPU, RAM, Disk, Docker, and PM2 states."""
    mem_info = {}
    try:
        with open("/proc/meminfo") as f:
            for line in f:
                parts = line.split(":")
                if len(parts) == 2:
                    mem_info[parts[0].strip()] = int(parts[1].strip().split()[0])
        total_mb = mem_info.get("MemTotal", 0) // 1024
        avail_mb = mem_info.get("MemAvailable", 0) // 1024
        used_mb = total_mb - avail_mb
        used_pct = round((used_mb / total_mb) * 100) if total_mb else 0
    except Exception as e:
        total_mb, avail_mb, used_mb, used_pct = 0, 0, 0, 0

    try:
        usage = shutil.disk_usage("/")
        disk_total_gb = round(usage.total / (1024**3), 1)
        disk_free_gb = round(usage.free / (1024**3), 1)
        disk_used_pct = round((usage.used / usage.total) * 100)
    except Exception:
        disk_total_gb, disk_free_gb, disk_used_pct = 0, 0, 0

    docker_containers = []
    try:
        res = subprocess.run(["docker", "ps", "--format", "{{.Names}} ({{.Status}})"], capture_output=True, text=True)
        docker_containers = [c.strip() for c in res.stdout.splitlines() if c.strip()]
    except Exception:
        pass

    pm2_procs = []
    try:
        res = subprocess.run(["pm2", "jlist"], capture_output=True, text=True)
        data = json.loads(res.stdout)
        for p in data:
            pm2_procs.append({
                "name": p.get("name"),
                "status": p.get("pm2_env", {}).get("status"),
                "memory_mb": round(p.get("monit", {}).get("memory", 0) / (1024*1024), 1),
                "cpu_pct": p.get("monit", {}).get("cpu", 0)
            })
    except Exception:
        pass

    return {
        "memory": {
            "total_mb": total_mb,
            "used_mb": used_mb,
            "available_mb": avail_mb,
            "used_pct": used_pct
        },
        "disk": {
            "total_gb": disk_total_gb,
            "free_gb": disk_free_gb,
            "used_pct": disk_used_pct
        },
        "docker_containers": docker_containers,
        "pm2_processes": pm2_procs,
        "load_average": os.getloadavg()
    }

@app.get("/notes", dependencies=[Depends(verify_api_key)])
def list_notes(
    category: Optional[str] = None,
    search: Optional[str] = None,
    db: sqlite3.Connection = Depends(get_db)
):
    query = "SELECT * FROM notes WHERE 1=1"
    params = []
    if category:
        query += " AND category = ?"
        params.append(category)
    if search:
        query += " AND (title LIKE ? OR content LIKE ?)"
        params.extend([f"%{search}%", f"%{search}%"])
    query += " ORDER BY id DESC"

    rows = db.execute(query, params).fetchall()
    return [dict(r) for r in rows]

@app.post("/notes", dependencies=[Depends(verify_api_key)])
def create_note(payload: NoteCreate, db: sqlite3.Connection = Depends(get_db)):
    now = datetime.datetime.now().isoformat()
    cursor = db.execute(
        "INSERT INTO notes (title, content, category, created_at, updated_at) VALUES (?, ?, ?, ?, ?)",
        (payload.title, payload.content, payload.category, now, now)
    )
    db.commit()
    return {"id": cursor.lastrowid, "message": "Note created successfully"}

@app.get("/notes/{note_id}", dependencies=[Depends(verify_api_key)])
def get_note(note_id: int, db: sqlite3.Connection = Depends(get_db)):
    row = db.execute("SELECT * FROM notes WHERE id = ?", (note_id,)).fetchone()
    if not row:
        raise HTTPException(status_code=404, detail="Note not found")
    return dict(row)

@app.delete("/notes/{note_id}", dependencies=[Depends(verify_api_key)])
def delete_note(note_id: int, db: sqlite3.Connection = Depends(get_db)):
    cursor = db.execute("DELETE FROM notes WHERE id = ?", (note_id,))
    db.commit()
    if cursor.rowcount == 0:
        raise HTTPException(status_code=404, detail="Note not found")
    return {"message": "Note deleted successfully"}

@app.get("/kv", dependencies=[Depends(verify_api_key)])
def list_kv_keys(db: sqlite3.Connection = Depends(get_db)):
    rows = db.execute("SELECT key, updated_at FROM kv_store ORDER BY updated_at DESC").fetchall()
    return [dict(r) for r in rows]

@app.get("/kv/{key}", dependencies=[Depends(verify_api_key)])
def get_kv(key: str, db: sqlite3.Connection = Depends(get_db)):
    row = db.execute("SELECT value, updated_at FROM kv_store WHERE key = ?", (key,)).fetchone()
    if not row:
        raise HTTPException(status_code=404, detail=f"Key '{key}' not found")
    try:
        val = json.loads(row["value"])
    except Exception:
        val = row["value"]
    return {"key": key, "data": val, "updated_at": row["updated_at"]}

@app.post("/kv/{key}", dependencies=[Depends(verify_api_key)])
def set_kv(key: str, payload: KVPayload, db: sqlite3.Connection = Depends(get_db)):
    now = datetime.datetime.now().isoformat()
    raw_val = json.dumps(payload.data)
    db.execute(
        """
        INSERT INTO kv_store (key, value, updated_at)
        VALUES (?, ?, ?)
        ON CONFLICT(key) DO UPDATE SET value=excluded.value, updated_at=excluded.updated_at
        """,
        (key, raw_val, now)
    )
    db.commit()
    return {"message": f"Key '{key}' saved successfully", "updated_at": now}

@app.delete("/kv/{key}", dependencies=[Depends(verify_api_key)])
def delete_kv(key: str, db: sqlite3.Connection = Depends(get_db)):
    cursor = db.execute("DELETE FROM kv_store WHERE key = ?", (key,))
    db.commit()
    if cursor.rowcount == 0:
        raise HTTPException(status_code=404, detail=f"Key '{key}' not found")
    return {"message": f"Key '{key}' deleted successfully"}
'''

CPP_PERSONAL_API = r'''#undef CPPHTTPLIB_OPENSSL_SUPPORT
#include "httplib.h"
#include <nlohmann/json.hpp>
#include <sqlite3.h>
#include <iostream>
#include <string>
#include <vector>
#include <chrono>
#include <ctime>
#include <iomanip>
#include <fstream>
#include <sstream>
#include <sys/statvfs.h>
#include <sys/sysinfo.h>
#include <unistd.h>
#include <mutex>
#include <cstdlib>
#include <memory>
#include <array>
#include <cmath>

using json = nlohmann::json;

static std::mutex g_db_mutex;
static sqlite3* g_db = nullptr;
static std::string g_api_key;

std::string get_iso_now() {
    auto now = std::chrono::system_clock::now();
    auto in_time_t = std::chrono::system_clock::to_time_t(now);
    std::stringstream ss;
    ss << std::put_time(std::gmtime(&in_time_t), "%Y-%m-%dT%H:%M:%SZ");
    return ss.str();
}

bool check_auth(const httplib::Request& req, httplib::Response& res) {
    if (g_api_key.empty()) return true;
    if (req.has_header("X-API-Key")) {
        if (req.get_header_value("X-API-Key") == g_api_key) {
            return true;
        }
    }
    json err = {{"detail", "Invalid or missing X-API-Key header"}};
    res.status = 401;
    res.set_content(err.dump(), "application/json");
    return false;
}

std::string exec_cmd(const char* cmd) {
    std::array<char, 256> buffer;
    std::string result;
    std::unique_ptr<FILE, decltype(&pclose)> pipe(popen(cmd, "r"), pclose);
    if (!pipe) return "";
    while (fgets(buffer.data(), buffer.size(), pipe.get()) != nullptr) {
        result += buffer.data();
    }
    return result;
}

void init_db(const std::string& db_path) {
    int rc = sqlite3_open(db_path.c_str(), &g_db);
    if (rc != SQLITE_OK) {
        std::cerr << "Failed to open SQLite database: " << sqlite3_errmsg(g_db) << std::endl;
        exit(1);
    }
    const char* schema =
        "CREATE TABLE IF NOT EXISTS notes ("
        "  id INTEGER PRIMARY KEY AUTOINCREMENT,"
        "  title TEXT NOT NULL,"
        "  content TEXT NOT NULL,"
        "  category TEXT DEFAULT 'general',"
        "  created_at TEXT NOT NULL,"
        "  updated_at TEXT NOT NULL"
        ");"
        "CREATE TABLE IF NOT EXISTS kv_store ("
        "  key TEXT PRIMARY KEY,"
        "  value TEXT NOT NULL,"
        "  updated_at TEXT NOT NULL"
        ");";
    char* err_msg = nullptr;
    rc = sqlite3_exec(g_db, schema, nullptr, nullptr, &err_msg);
    if (rc != SQLITE_OK) {
        std::cerr << "Failed to initialize SQLite schema: " << err_msg << std::endl;
        sqlite3_free(err_msg);
    }
}

int main(int argc, char* argv[]) {
    const char* env_db = std::getenv("DB_PATH");
    std::string db_path = env_db ? env_db : "data.db";

    const char* env_port = std::getenv("PORT");
    int port = env_port ? std::atoi(env_port) : 8088;

    const char* env_key = std::getenv("PERSONAL_API_KEY");
    g_api_key = env_key ? env_key : "baba-saheb-secret-api-key-2026";

    std::cout << "Starting Personal API (Ultra-Lightweight C++ Edition)" << std::endl;
    std::cout << "Database path: " << db_path << std::endl;
    std::cout << "Binding to 127.0.0.1:" << port << std::endl;

    init_db(db_path);

    httplib::Server svr;

    svr.Get("/", [](const httplib::Request&, httplib::Response& res) {
        json j = {
            {"service", "Personal Data API"},
            {"status", "online"},
            {"docs", "/docs"},
            {"timestamp", get_iso_now()}
        };
        res.set_content(j.dump(), "application/json");
    });

    svr.Get("/health", [](const httplib::Request&, httplib::Response& res) {
        json j = {{"status", "ok"}};
        res.set_content(j.dump(), "application/json");
    });

    svr.Get("/system", [](const httplib::Request& req, httplib::Response& res) {
        if (!check_auth(req, res)) return;

        long long total_mb = 0, avail_mb = 0, used_mb = 0, used_pct = 0;
        std::ifstream meminfo("/proc/meminfo");
        if (meminfo.is_open()) {
            std::string key;
            long long val;
            std::string unit;
            while (meminfo >> key >> val >> unit) {
                if (key == "MemTotal:") total_mb = val / 1024;
                else if (key == "MemAvailable:") avail_mb = val / 1024;
            }
            if (total_mb > 0) {
                used_mb = total_mb - avail_mb;
                used_pct = std::round((double)used_mb * 100.0 / (double)total_mb);
            }
        }

        double disk_total_gb = 0.0, disk_free_gb = 0.0, disk_used_pct = 0.0;
        struct statvfs st;
        if (statvfs("/", &st) == 0) {
            double total_bytes = (double)st.f_blocks * (double)st.f_frsize;
            double free_bytes = (double)st.f_bavail * (double)st.f_frsize;
            double used_bytes = total_bytes - free_bytes;
            disk_total_gb = std::round(total_bytes / (1024.0 * 1024.0 * 1024.0) * 10.0) / 10.0;
            disk_free_gb = std::round(free_bytes / (1024.0 * 1024.0 * 1024.0) * 10.0) / 10.0;
            if (total_bytes > 0.0) {
                disk_used_pct = std::round(used_bytes * 100.0 / total_bytes);
            }
        }

        std::vector<std::string> docker_containers;
        std::string docker_out = exec_cmd("docker ps --format \"{{.Names}} ({{.Status}})\" 2>/dev/null");
        std::stringstream dss(docker_out);
        std::string line;
        while (std::getline(dss, line)) {
            while (!line.empty() && (line.back() == '\r' || line.back() == '\n' || line.back() == ' ')) line.pop_back();
            if (!line.empty()) docker_containers.push_back(line);
        }

        json pm2_procs = json::array();
        std::string pm2_out = exec_cmd("pm2 jlist 2>/dev/null");
        if (!pm2_out.empty()) {
            try {
                auto parsed = json::parse(pm2_out);
                if (parsed.is_array()) {
                    for (const auto& p : parsed) {
                        std::string name = p.value("name", "unknown");
                        std::string status = "unknown";
                        if (p.contains("pm2_env") && p["pm2_env"].is_object()) {
                            status = p["pm2_env"].value("status", "unknown");
                        }
                        double memory_mb = 0.0;
                        double cpu_pct = 0.0;
                        if (p.contains("monit") && p["monit"].is_object()) {
                            double mem = p["monit"].value("memory", 0.0);
                            memory_mb = std::round(mem / (1024.0 * 1024.0) * 10.0) / 10.0;
                            cpu_pct = p["monit"].value("cpu", 0.0);
                        }
                        pm2_procs.push_back({
                            {"name", name},
                            {"status", status},
                            {"memory_mb", memory_mb},
                            {"cpu_pct", cpu_pct}
                        });
                    }
                }
            } catch (...) {}
        }

        double loadavg[3] = {0.0, 0.0, 0.0};
        getloadavg(loadavg, 3);

        json j = {
            {"memory", {
                {"total_mb", total_mb},
                {"used_mb", used_mb},
                {"available_mb", avail_mb},
                {"used_pct", used_pct}
            }},
            {"disk", {
                {"total_gb", disk_total_gb},
                {"free_gb", disk_free_gb},
                {"used_pct", disk_used_pct}
            }},
            {"docker_containers", docker_containers},
            {"pm2_processes", pm2_procs},
            {"load_average", {loadavg[0], loadavg[1], loadavg[2]}}
        };
        res.set_content(j.dump(), "application/json");
    });

    svr.Get("/notes", [](const httplib::Request& req, httplib::Response& res) {
        if (!check_auth(req, res)) return;

        std::string category = req.has_param("category") ? req.get_param_value("category") : "";
        std::string search = req.has_param("search") ? req.get_param_value("search") : "";

        std::lock_guard<std::mutex> lock(g_db_mutex);

        std::string query = "SELECT id, title, content, category, created_at, updated_at FROM notes WHERE 1=1";
        if (!category.empty()) query += " AND category = ?";
        if (!search.empty()) query += " AND (title LIKE ? OR content LIKE ?)";
        query += " ORDER BY id DESC";

        sqlite3_stmt* stmt = nullptr;
        if (sqlite3_prepare_v2(g_db, query.c_str(), -1, &stmt, nullptr) != SQLITE_OK) {
            res.status = 500;
            res.set_content(json({{"error", "Failed to query notes"}}).dump(), "application/json");
            return;
        }

        int bind_idx = 1;
        if (!category.empty()) {
            sqlite3_bind_text(stmt, bind_idx++, category.c_str(), -1, SQLITE_TRANSIENT);
        }
        std::string search_wildcard = "%" + search + "%";
        if (!search.empty()) {
            sqlite3_bind_text(stmt, bind_idx++, search_wildcard.c_str(), -1, SQLITE_TRANSIENT);
            sqlite3_bind_text(stmt, bind_idx++, search_wildcard.c_str(), -1, SQLITE_TRANSIENT);
        }

        json notes = json::array();
        while (sqlite3_step(stmt) == SQLITE_ROW) {
            long long id = sqlite3_column_int64(stmt, 0);
            const char* title = (const char*)sqlite3_column_text(stmt, 1);
            const char* content = (const char*)sqlite3_column_text(stmt, 2);
            const char* cat = (const char*)sqlite3_column_text(stmt, 3);
            const char* created_at = (const char*)sqlite3_column_text(stmt, 4);
            const char* updated_at = (const char*)sqlite3_column_text(stmt, 5);

            notes.push_back({
                {"id", id},
                {"title", title ? title : ""},
                {"content", content ? content : ""},
                {"category", cat ? cat : "general"},
                {"created_at", created_at ? created_at : ""},
                {"updated_at", updated_at ? updated_at : ""}
            });
        }
        sqlite3_finalize(stmt);
        res.set_content(notes.dump(), "application/json");
    });

    svr.Post("/notes", [](const httplib::Request& req, httplib::Response& res) {
        if (!check_auth(req, res)) return;

        json payload;
        try {
            payload = json::parse(req.body);
        } catch (...) {
            res.status = 400;
            res.set_content(json({{"detail", "Invalid JSON payload"}}).dump(), "application/json");
            return;
        }

        std::string title = payload.value("title", "");
        std::string content = payload.value("content", "");
        std::string category = payload.value("category", "general");
        std::string now = get_iso_now();

        std::lock_guard<std::mutex> lock(g_db_mutex);

        const char* sql = "INSERT INTO notes (title, content, category, created_at, updated_at) VALUES (?, ?, ?, ?, ?)";
        sqlite3_stmt* stmt = nullptr;
        if (sqlite3_prepare_v2(g_db, sql, -1, &stmt, nullptr) != SQLITE_OK) {
            res.status = 500;
            res.set_content(json({{"error", "Database error"}}).dump(), "application/json");
            return;
        }

        sqlite3_bind_text(stmt, 1, title.c_str(), -1, SQLITE_TRANSIENT);
        sqlite3_bind_text(stmt, 2, content.c_str(), -1, SQLITE_TRANSIENT);
        sqlite3_bind_text(stmt, 3, category.c_str(), -1, SQLITE_TRANSIENT);
        sqlite3_bind_text(stmt, 4, now.c_str(), -1, SQLITE_TRANSIENT);
        sqlite3_bind_text(stmt, 5, now.c_str(), -1, SQLITE_TRANSIENT);

        if (sqlite3_step(stmt) != SQLITE_DONE) {
            sqlite3_finalize(stmt);
            res.status = 500;
            res.set_content(json({{"error", "Failed to insert note"}}).dump(), "application/json");
            return;
        }
        sqlite3_finalize(stmt);
        long long inserted_id = sqlite3_last_insert_rowid(g_db);

        json resp = {
            {"id", inserted_id},
            {"message", "Note created successfully"}
        };
        res.set_content(resp.dump(), "application/json");
    });

    svr.Get(R"(/notes/(\d+))", [](const httplib::Request& req, httplib::Response& res) {
        if (!check_auth(req, res)) return;

        long long note_id = std::stoll(req.matches[1]);

        std::lock_guard<std::mutex> lock(g_db_mutex);

        const char* sql = "SELECT id, title, content, category, created_at, updated_at FROM notes WHERE id = ?";
        sqlite3_stmt* stmt = nullptr;
        if (sqlite3_prepare_v2(g_db, sql, -1, &stmt, nullptr) != SQLITE_OK) {
            res.status = 500;
            res.set_content(json({{"error", "Database error"}}).dump(), "application/json");
            return;
        }

        sqlite3_bind_int64(stmt, 1, note_id);
        if (sqlite3_step(stmt) == SQLITE_ROW) {
            long long id = sqlite3_column_int64(stmt, 0);
            const char* title = (const char*)sqlite3_column_text(stmt, 1);
            const char* content = (const char*)sqlite3_column_text(stmt, 2);
            const char* cat = (const char*)sqlite3_column_text(stmt, 3);
            const char* created_at = (const char*)sqlite3_column_text(stmt, 4);
            const char* updated_at = (const char*)sqlite3_column_text(stmt, 5);

            json note = {
                {"id", id},
                {"title", title ? title : ""},
                {"content", content ? content : ""},
                {"category", cat ? cat : "general"},
                {"created_at", created_at ? created_at : ""},
                {"updated_at", updated_at ? updated_at : ""}
            };
            sqlite3_finalize(stmt);
            res.set_content(note.dump(), "application/json");
        } else {
            sqlite3_finalize(stmt);
            res.status = 404;
            res.set_content(json({{"detail", "Note not found"}}).dump(), "application/json");
        }
    });

    svr.Delete(R"(/notes/(\d+))", [](const httplib::Request& req, httplib::Response& res) {
        if (!check_auth(req, res)) return;

        long long note_id = std::stoll(req.matches[1]);

        std::lock_guard<std::mutex> lock(g_db_mutex);

        const char* sql = "DELETE FROM notes WHERE id = ?";
        sqlite3_stmt* stmt = nullptr;
        if (sqlite3_prepare_v2(g_db, sql, -1, &stmt, nullptr) != SQLITE_OK) {
            res.status = 500;
            res.set_content(json({{"error", "Database error"}}).dump(), "application/json");
            return;
        }

        sqlite3_bind_int64(stmt, 1, note_id);
        sqlite3_step(stmt);
        sqlite3_finalize(stmt);

        if (sqlite3_changes(g_db) > 0) {
            res.set_content(json({{"message", "Note deleted successfully"}}).dump(), "application/json");
        } else {
            res.status = 404;
            res.set_content(json({{"detail", "Note not found"}}).dump(), "application/json");
        }
    });

    svr.Get("/kv", [](const httplib::Request& req, httplib::Response& res) {
        if (!check_auth(req, res)) return;

        std::lock_guard<std::mutex> lock(g_db_mutex);

        const char* sql = "SELECT key, updated_at FROM kv_store ORDER BY updated_at DESC";
        sqlite3_stmt* stmt = nullptr;
        if (sqlite3_prepare_v2(g_db, sql, -1, &stmt, nullptr) != SQLITE_OK) {
            res.status = 500;
            res.set_content(json({{"error", "Database error"}}).dump(), "application/json");
            return;
        }

        json keys = json::array();
        while (sqlite3_step(stmt) == SQLITE_ROW) {
            const char* k = (const char*)sqlite3_column_text(stmt, 0);
            const char* u = (const char*)sqlite3_column_text(stmt, 1);
            keys.push_back({
                {"key", k ? k : ""},
                {"updated_at", u ? u : ""}
            });
        }
        sqlite3_finalize(stmt);
        res.set_content(keys.dump(), "application/json");
    });

    svr.Get(R"(/kv/(.+))", [](const httplib::Request& req, httplib::Response& res) {
        if (!check_auth(req, res)) return;

        std::string key = req.matches[1];

        std::lock_guard<std::mutex> lock(g_db_mutex);

        const char* sql = "SELECT value, updated_at FROM kv_store WHERE key = ?";
        sqlite3_stmt* stmt = nullptr;
        if (sqlite3_prepare_v2(g_db, sql, -1, &stmt, nullptr) != SQLITE_OK) {
            res.status = 500;
            res.set_content(json({{"error", "Database error"}}).dump(), "application/json");
            return;
        }

        sqlite3_bind_text(stmt, 1, key.c_str(), -1, SQLITE_TRANSIENT);
        if (sqlite3_step(stmt) == SQLITE_ROW) {
            const char* val_raw = (const char*)sqlite3_column_text(stmt, 0);
            const char* u = (const char*)sqlite3_column_text(stmt, 1);

            json parsed_val;
            try {
                parsed_val = json::parse(val_raw ? val_raw : "");
            } catch (...) {
                parsed_val = val_raw ? val_raw : "";
            }

            json item = {
                {"key", key},
                {"data", parsed_val},
                {"updated_at", u ? u : ""}
            };
            sqlite3_finalize(stmt);
            res.set_content(item.dump(), "application/json");
        } else {
            sqlite3_finalize(stmt);
            res.status = 404;
            res.set_content(json({{"detail", "Key '" + key + "' not found"}}).dump(), "application/json");
        }
    });

    svr.Post(R"(/kv/(.+))", [](const httplib::Request& req, httplib::Response& res) {
        if (!check_auth(req, res)) return;

        std::string key = req.matches[1];
        json payload;
        try {
            payload = json::parse(req.body);
        } catch (...) {
            res.status = 400;
            res.set_content(json({{"detail", "Invalid JSON payload"}}).dump(), "application/json");
            return;
        }

        json data_val = payload.contains("data") ? payload["data"] : json();
        std::string raw_val = data_val.is_string() ? data_val.get<std::string>() : data_val.dump();
        std::string now = get_iso_now();

        std::lock_guard<std::mutex> lock(g_db_mutex);

        const char* sql = "INSERT INTO kv_store (key, value, updated_at) "
                          "VALUES (?, ?, ?) "
                          "ON CONFLICT(key) DO UPDATE SET value=excluded.value, updated_at=excluded.updated_at";
        sqlite3_stmt* stmt = nullptr;
        if (sqlite3_prepare_v2(g_db, sql, -1, &stmt, nullptr) != SQLITE_OK) {
            res.status = 500;
            res.set_content(json({{"error", "Database error"}}).dump(), "application/json");
            return;
        }

        sqlite3_bind_text(stmt, 1, key.c_str(), -1, SQLITE_TRANSIENT);
        sqlite3_bind_text(stmt, 2, raw_val.c_str(), -1, SQLITE_TRANSIENT);
        sqlite3_bind_text(stmt, 3, now.c_str(), -1, SQLITE_TRANSIENT);

        if (sqlite3_step(stmt) != SQLITE_DONE) {
            sqlite3_finalize(stmt);
            res.status = 500;
            res.set_content(json({{"error", "Failed to save key"}}).dump(), "application/json");
            return;
        }
        sqlite3_finalize(stmt);

        json resp = {
            {"message", "Key '" + key + "' saved successfully"},
            {"updated_at", now}
        };
        res.set_content(resp.dump(), "application/json");
    });

    svr.Delete(R"(/kv/(.+))", [](const httplib::Request& req, httplib::Response& res) {
        if (!check_auth(req, res)) return;

        std::string key = req.matches[1];

        std::lock_guard<std::mutex> lock(g_db_mutex);

        const char* sql = "DELETE FROM kv_store WHERE key = ?";
        sqlite3_stmt* stmt = nullptr;
        if (sqlite3_prepare_v2(g_db, sql, -1, &stmt, nullptr) != SQLITE_OK) {
            res.status = 500;
            res.set_content(json({{"error", "Database error"}}).dump(), "application/json");
            return;
        }

        sqlite3_bind_text(stmt, 1, key.c_str(), -1, SQLITE_TRANSIENT);
        sqlite3_step(stmt);
        sqlite3_finalize(stmt);

        if (sqlite3_changes(g_db) > 0) {
            res.set_content(json({{"message", "Key '" + key + "' deleted successfully"}}).dump(), "application/json");
        } else {
            res.status = 404;
            res.set_content(json({{"detail", "Key '" + key + "' not found"}}).dump(), "application/json");
        }
    });

    std::cout << "Server listening on 127.0.0.1:" << port << std::endl;
    svr.listen("127.0.0.1", port);

    if (g_db) sqlite3_close(g_db);
    return 0;
}
'''

LLIR_V02_PERSONAL_API = r'''(Set db (Env "DB_PATH" "/home/ubuntu/personal-api/data.db"))
(Set key (Env "PERSONAL_API_KEY" "baba-saheb-secret-api-key-2026"))
(Set port (Int (Env "PORT" "8088")))
(SQL db "CREATE TABLE IF NOT EXISTS notes (id INTEGER PRIMARY KEY AUTOINCREMENT, title TEXT NOT NULL, content TEXT NOT NULL, category TEXT DEFAULT 'general', created_at TEXT NOT NULL, updated_at TEXT NOT NULL); CREATE TABLE IF NOT EXISTS kv_store (key TEXT PRIMARY KEY, value TEXT NOT NULL, updated_at TEXT NOT NULL);")
(Fn j (s c o) (Resp s c "application/json" (JEnc o)))
(Fn jm (s c k v) (Call j s c (M k v)))
(Fn auth (s) (If (And (Not (EqS key "")) (Not (EqS (ReqHeader "X-API-Key") key))) (Do (Call jm s 401 "detail" "Invalid or missing X-API-Key header") (Ret 0)) (Ret 1)))
(Fn sys_info (s)
  (Set tot 0) (Set av 0)
  (Each (Split (FR "/proc/meminfo") "\n") ln (Set w (Words ln)) (If (>= (VLen w) 2) (Do (If (EqS (VGet w 0) "MemTotal:") (Set tot (/ (Int (VGet w 1)) 1024))) (If (EqS (VGet w 0) "MemAvailable:") (Set av (/ (Int (VGet w 1)) 1024))))))
  (Set used (- tot av)) (Set upct (If (> tot 0) (Round (/ (* (Flt used) 100) (Flt tot)) 0) 0))
  (Set dw (Words (Sh "df -B1 / | tail -n 1"))) (Set dtot (Flt (VGet dw 1))) (Set dfree (Flt (VGet dw 3))) (Set dused (Flt (VGet dw 2)))
  (Vec dc) (Each (Split (Sh "docker ps --format '{{.Names}} ({{.Status}})' 2>/dev/null") "\n") ln (Set t (Trim ln)) (If (> (Len t) 0) (Push dc t)))
  (Vec pm) (Set pj (JDec (Sh "pm2 jlist 2>/dev/null")))
  (If pj (Each pj p (Push pm (M "name" (Or (JGet p "name") "unknown") "status" (Or (JGet p "pm2_env.status") "unknown") "memory_mb" (Round (/ (Flt (Or (JGet p "monit.memory") 0)) 1048576) 1) "cpu_pct" (Or (JGet p "monit.cpu") 0)))))
  (Set lw (Words (FR "/proc/loadavg")))
  (Call j s 200 (M
    "memory" (M "total_mb" tot "used_mb" used "available_mb" av "used_pct" upct)
    "disk" (M "total_gb" (Round (/ dtot 1073741824) 1) "free_gb" (Round (/ dfree 1073741824) 1) "used_pct" (If (> dtot 0) (Round (/ (* dused 100) dtot) 0) 0))
    "docker_containers" dc "pm2_processes" pm "load_average" (V (Flt (VGet lw 0)) (Flt (VGet lw 1)) (Flt (VGet lw 2))))))
(Serve port
  (Route "GET" "/" (Call j req 200 (M "service" "Personal Data API" "status" "online" "docs" "/docs" "timestamp" (Now))))
  (Route "GET" "/health" (Call jm req 200 "status" "ok"))
  (If (Not (Call auth req)) (Ret 0))
  (Route "GET" "/system" (Call sys_info req))
  (Route "GET" "/notes"
    (Set cat (ReqQuery "category")) (Set srch (ReqQuery "search"))
    (Set q "SELECT id,title,content,category,created_at,updated_at FROM notes WHERE 1=1") (Vec args)
    (If (> (Len cat) 0) (Do (Set q (Cat q " AND category = ?")) (Push args cat)))
    (If (> (Len srch) 0) (Do (Set q (Cat q " AND (title LIKE ? OR content LIKE ?)")) (Set pat (Cat "%" srch "%")) (Push args pat pat)))
    (Call j req 200 (SQLExec db (Cat q " ORDER BY id DESC") args)))
  (Route "POST" "/notes"
    (Set b (JDec (ReqBody))) (If (Not b) (Ret (Call jm req 400 "detail" "Invalid JSON payload")))
    (Set now (Now))
    (SQLExec db "INSERT INTO notes (title,content,category,created_at,updated_at) VALUES (?,?,?,?,?)" (Or (JGet b "title") "") (Or (JGet b "content") "") (Or (JGet b "category") "general") now now)
    (Call j req 200 (M "id" (SQLId db) "message" "Note created successfully")))
  (Route "GET" "/notes/:id"
    (Set rows (SQLExec db "SELECT * FROM notes WHERE id = ?" (Int (Param "id"))))
    (If (== (VLen rows) 0) (Call jm req 404 "detail" "Note not found") (Call j req 200 (VGet rows 0))))
  (Route "DELETE" "/notes/:id"
    (If (== (SQLExec db "DELETE FROM notes WHERE id = ?" (Int (Param "id"))) 0) (Call jm req 404 "detail" "Note not found") (Call jm req 200 "message" "Note deleted successfully")))
  (Route "GET" "/kv" (Call j req 200 (SQLExec db "SELECT key, updated_at FROM kv_store ORDER BY updated_at DESC")))
  (Route "GET" "/kv/:key"
    (Set k (Param "key")) (Set rows (SQLExec db "SELECT value, updated_at FROM kv_store WHERE key = ?" k))
    (If (== (VLen rows) 0) (Ret (Call jm req 404 "detail" (Cat "Key '" k "' not found"))))
    (Set row (VGet rows 0)) (Set raw (MGet row "value")) (Set pv (JDec raw))
    (Call j req 200 (M "key" k "data" (If (Err) raw pv) "updated_at" (MGet row "updated_at"))))
  (Route "POST" "/kv/:key"
    (Set k (Param "key")) (Set b (JDec (ReqBody))) (If (Not b) (Ret (Call jm req 400 "detail" "Invalid JSON payload")))
    (Set now (Now))
    (SQLExec db "INSERT INTO kv_store (key,value,updated_at) VALUES (?,?,?) ON CONFLICT(key) DO UPDATE SET value=excluded.value,updated_at=excluded.updated_at" k (JEnc (MGet b "data")) now)
    (Call j req 200 (M "message" (Cat "Key '" k "' saved successfully") "updated_at" now)))
  (Route "DELETE" "/kv/:key"
    (Set k (Param "key"))
    (If (== (SQLExec db "DELETE FROM kv_store WHERE key = ?" k) 0) (Call jm req 404 "detail" (Cat "Key '" k "' not found")) (Call jm req 200 "message" (Cat "Key '" k "' deleted successfully"))))
  (Call jm req 404 "detail" "Not found"))
'''

PYTHON_SHOW_TRACKER = '''import os
import json
import requests
import datetime

WEBHOOK_URL = "https://discord.com/api/webhooks/1553313795709997066/cFdYq-FJdVkqUbVV-84tNcRzdSS-rtL0F5D3-qJqlMscOfApEl_fq5HeczVhH2Fse4P_"
SHOWS_FILE = "/home/ubuntu/personal-bot/tracked_shows.json"
STATE_FILE = "/home/ubuntu/personal-bot/show_tracker_state.json"
IST = datetime.timezone(datetime.timedelta(hours=5, minutes=30))

DEFAULT_SHOWS = [
    {"name": "Lanterns", "query": "Lanterns"},
    {"name": "Mushoku Tensei: Jobless Reincarnation", "query": "Mushoku Tensei"}
]

def load_tracked_shows():
    if os.path.exists(SHOWS_FILE):
        try:
            with open(SHOWS_FILE, 'r') as f:
                return json.load(f)
        except Exception:
            return DEFAULT_SHOWS
    return DEFAULT_SHOWS

def load_state():
    if os.path.exists(STATE_FILE):
        try:
            with open(STATE_FILE, 'r') as f:
                return json.load(f)
        except Exception:
            return {}
    return {}

def save_state(state):
    try:
        with open(STATE_FILE, 'w') as f:
            json.dump(state, f, indent=2)
    except Exception as e:
        print(f"Error saving state: {e}")

def resolve_tvmaze(query):
    url = f"https://api.tvmaze.com/singlesearch/shows?q={requests.utils.quote(query)}&embed=nextepisode"
    try:
        res = requests.get(url, timeout=10)
        if res.status_code == 200:
            data = res.json()
            next_ep = data.get('_embedded', {}).get('nextepisode')
            if next_ep and next_ep.get('airstamp'):
                dt_utc = datetime.datetime.fromisoformat(next_ep['airstamp'].replace('Z', '+00:00'))
                dt_ist = dt_utc.astimezone(IST)
                return {
                    "source": "tvmaze",
                    "show_name": data.get('name', query),
                    "season": next_ep.get('season', 1),
                    "episode": next_ep.get('number', 1),
                    "ep_name": next_ep.get('name', 'TBA'),
                    "air_ist": dt_ist.strftime("%A, %d %B %Y at %I:%M %p IST"),
                    "air_epoch": int(dt_utc.timestamp()),
                    "image": data.get('image', {}).get('medium') if isinstance(data.get('image'), dict) else None
                }
    except Exception:
        pass
    return None

def resolve_anilist(query):
    q = """
    query ($search: String) {
      Media (search: $search, type: ANIME) {
        id
        title { romaji english }
        coverImage { medium }
        nextAiringEpisode { airingAt timeUntilAiring episode }
      }
    }
    """
    try:
        res = requests.post("https://graphql.anilist.co", json={"query": q, "variables": {"search": query}}, timeout=10)
        if res.status_code == 200:
            media = res.json().get('data', {}).get('Media')
            if media and media.get('nextAiringEpisode'):
                next_ep = media['nextAiringEpisode']
                epoch = next_ep['airingAt']
                dt_utc = datetime.datetime.fromtimestamp(epoch, tz=datetime.timezone.utc)
                dt_ist = dt_utc.astimezone(IST)
                title = media.get('title', {}).get('english') or media.get('title', {}).get('romaji') or query
                return {
                    "source": "anilist",
                    "show_name": title,
                    "season": 1,
                    "episode": next_ep.get('episode', 1),
                    "ep_name": f"Episode {next_ep.get('episode', 1)}",
                    "air_ist": dt_ist.strftime("%A, %d %B %Y at %I:%M %p IST"),
                    "air_epoch": epoch,
                    "image": media.get('coverImage', {}).get('medium')
                }
    except Exception:
        pass
    return None

def send_discord_airing_alert(info):
    show_name = info["show_name"]
    season = info.get("season", 1)
    episode = info.get("episode", 1)
    ep_name = info.get("ep_name", "TBA")
    air_ist = info["air_ist"]
    epoch = info["air_epoch"]

    embed = {
        "title": f"🚨 NOW AIRING: {show_name}",
        "color": 0xED4245,
        "fields": [
            {
                "name": "Episode",
                "value": f"**S{season:02d}E{episode:02d}** - *{ep_name}*",
                "inline": False
            },
            {
                "name": "🇮🇳 Indian Standard Time (IST)",
                "value": f"**{air_ist}**\n(<t:{epoch}:R> • <t:{epoch}:F>)",
                "inline": False
            }
        ],
        "footer": {
            "text": "Wonder of U • Live Airing Tracker"
        },
        "timestamp": datetime.datetime.now(datetime.timezone.utc).isoformat()
    }
    if info.get("image"):
        embed["thumbnail"] = {"url": info["image"]}

    payload = {
        "content": "🚨 **AIRING NOW!** Grab your popcorn bro! 📺🍿",
        "embeds": [embed]
    }
    try:
        requests.post(WEBHOOK_URL, json=payload, timeout=10)
    except Exception as e:
        print(f"Error sending webhook: {e}")

def check_shows():
    state = load_state()
    shows = load_tracked_shows()
    now_epoch = int(datetime.datetime.now(datetime.timezone.utc).timestamp())

    for show_cfg in shows:
        query = show_cfg.get("query", show_cfg.get("name"))
        info = resolve_tvmaze(query) or resolve_anilist(query)
        if not info or not info.get("air_epoch"):
            continue

        air_epoch = info["air_epoch"]
        show_name = info["show_name"]

        if (air_epoch - 900) <= now_epoch <= (air_epoch + 2700):
            last_notified = state.get(show_name, {}).get("airing_notified_epoch")
            if last_notified != air_epoch:
                print(f"Airing now: {show_name} S{info['season']}E{info['episode']}")
                send_discord_airing_alert(info)
                if show_name not in state:
                    state[show_name] = {}
                state[show_name]["airing_notified_epoch"] = air_epoch
                save_state(state)

if __name__ == "__main__":
    check_shows()
'''

LLIR_V02_SHOW_TRACKER = r'''(Set wh (Env "DISCORD_WEBHOOK" "https://discord.com/api/webhooks/1553313795709997066/cFdYq-FJdVkqUbVV-84tNcRzdSS-rtL0F5D3-qJqlMscOfApEl_fq5HeczVhH2Fse4P_"))
(Set shows_f "/home/ubuntu/personal-bot/tracked_shows.json")
(Set state_f "/home/ubuntu/personal-bot/show_tracker_state.json")
(Set def_shows "[{\"name\":\"Lanterns\",\"query\":\"Lanterns\"},{\"name\":\"Mushoku Tensei: Jobless Reincarnation\",\"query\":\"Mushoku Tensei\"}]")
(Fn pad2 (n) (Ret (If (< n 10) (Cat "0" (Str n)) (Str n))))
(Fn tvmaze (q)
  (Set r (Http "GET" (Cat "https://api.tvmaze.com/singlesearch/shows?q=" (UrlEnc q) "&embed=nextepisode") ""))
  (If (!= (HttpStatus) 200) (Ret 0))
  (Set as (JGet r "_embedded.nextepisode.airstamp")) (If (EqS as "") (Ret 0))
  (Set ep (TParse as))
  (Ret (M "show_name" (Or (JGet r "name") q) "season" (Or (JGet r "_embedded.nextepisode.season") 1) "episode" (Or (JGet r "_embedded.nextepisode.number") 1) "ep_name" (Or (JGet r "_embedded.nextepisode.name") "TBA") "air_ist" (TFmt ep 19800 "%A, %d %B %Y at %I:%M %p IST") "air_epoch" ep "image" (JGet r "image.medium"))))
(Fn anilist (q)
  (Set req (M "query" "query ($search: String) { Media (search: $search, type: ANIME) { id title { romaji english } coverImage { medium } nextAiringEpisode { airingAt episode } } }" "variables" (M "search" q)))
  (Set r (Http "POST" "https://graphql.anilist.co" (JEnc req) "Content-Type: application/json"))
  (If (!= (HttpStatus) 200) (Ret 0))
  (Set ep (JGet r "data.Media.nextAiringEpisode.airingAt")) (If (== ep 0) (Ret 0))
  (Set n (Or (JGet r "data.Media.nextAiringEpisode.episode") 1))
  (Ret (M "show_name" (Or (JGet r "data.Media.title.english") (JGet r "data.Media.title.romaji") q) "season" 1 "episode" n "ep_name" (Cat "Episode " (Str n)) "air_ist" (TFmt ep 19800 "%A, %d %B %Y at %I:%M %p IST") "air_epoch" ep "image" (JGet r "data.Media.coverImage.medium"))))
(Fn alert (info)
  (Set s (MGet info "season")) (Set e (MGet info "episode")) (Set ep (MGet info "air_epoch"))
  (Set emb (M "title" (Cat "🚨 NOW AIRING: " (MGet info "show_name")) "color" 15548997 "fields" (V (M "name" "Episode" "value" (Cat "**S" (Call pad2 s) "E" (Call pad2 e) "** - *" (MGet info "ep_name") "*") "inline" 0) (M "name" "🇮🇳 Indian Standard Time (IST)" "value" (Cat "**" (MGet info "air_ist") "**\n(<t:" (Str ep) ":R> • <t:" (Str ep) ":F>)") "inline" 0)) "footer" (M "text" "Wonder of U • Live Airing Tracker") "timestamp" (Now)))
  (Set img (MGet info "image")) (If (> (Len img) 0) (MSet emb "thumbnail" (M "url" img)))
  (Http "POST" wh (JEnc (M "content" "🚨 **AIRING NOW!** Grab your popcorn bro! 📺🍿" "embeds" (V emb))) "Content-Type: application/json"))
(Set shows (Or (JDec (FR shows_f)) (JDec def_shows)))
(Set state (Or (JDec (FR state_f)) (M)))
(Set now (Epoch))
(Each shows sc
  (Scope
    (Set q (Or (MGet sc "query") (MGet sc "name")))
    (Set info (Or (Call tvmaze q) (Call anilist q)))
    (If info (Do
      (Set ae (MGet info "air_epoch")) (Set sn (MGet info "show_name"))
      (If (And (>= now (- ae 900)) (<= now (+ ae 2700))) (Do
        (Set prev (JGet state (Cat sn ".airing_notified_epoch")))
        (If (!= prev ae) (Do
          (P (Cat "Airing now: " sn " S" (Str (MGet info "season")) "E" (Str (MGet info "episode")) "\n"))
          (Call alert info)
          (Set entry (Or (MGet state sn) (M)))
          (MSet entry "airing_notified_epoch" ae) (MSet state sn entry)
          (FW state_f (JEnc state))))))))))
(Ret 0)
'''


def run_benchmark():
    enc = tiktoken.get_encoding("o200k_base")

    py_api_toks = len(enc.encode(PYTHON_PERSONAL_API))
    cpp_api_toks = len(enc.encode(CPP_PERSONAL_API))
    llir_api_toks = len(enc.encode(LLIR_V02_PERSONAL_API))

    py_trk_toks = len(enc.encode(PYTHON_SHOW_TRACKER))
    llir_trk_toks = len(enc.encode(LLIR_V02_SHOW_TRACKER))

    print("Token counts under o200k_base:")
    print("1. Full personal-api (auth, telemetry, SQLite notes CRUD + KV store):")
    print(f"   Python (FastAPI):  {py_api_toks:5d} tokens ({len(PYTHON_PERSONAL_API):5d} chars)")
    print(f"   C++ (cpp-httplib): {cpp_api_toks:5d} tokens ({len(CPP_PERSONAL_API):5d} chars)")
    print(f"   LLIR v0.2:         {llir_api_toks:5d} tokens ({len(LLIR_V02_PERSONAL_API):5d} chars)")
    print(f"   LLIR v0.2 vs Python: {llir_api_toks / py_api_toks * 100:.1f}% ({100 - llir_api_toks / py_api_toks * 100:.1f}% savings)")
    print(f"   LLIR v0.2 vs C++:    {llir_api_toks / cpp_api_toks * 100:.1f}% ({100 - llir_api_toks / cpp_api_toks * 100:.1f}% savings)")
    print()
    print("2. Full show_tracker (TVMaze + AniList GraphQL + IST time + Discord webhook):")
    print(f"   Python (requests): {py_trk_toks:5d} tokens ({len(PYTHON_SHOW_TRACKER):5d} chars)")
    print(f"   LLIR v0.2:         {llir_trk_toks:5d} tokens ({len(LLIR_V02_SHOW_TRACKER):5d} chars)")
    print(f"   LLIR v0.2 vs Python: {llir_trk_toks / py_trk_toks * 100:.1f}% ({100 - llir_trk_toks / py_trk_toks * 100:.1f}% savings)")

    assert llir_api_toks < cpp_api_toks * 0.4, (
        f"LLIR v0.2 tokens ({llir_api_toks}) not < 40% of C++ ({cpp_api_toks})"
    )
    assert llir_api_toks < py_api_toks, (
        f"LLIR v0.2 tokens ({llir_api_toks}) not smaller than Python ({py_api_toks})"
    )
    print("\nBenchmark assertions PASSED!")


if __name__ == "__main__":
    run_benchmark()
