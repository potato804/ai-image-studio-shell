use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::thread;
use tauri::{Url, WebviewUrl, WebviewWindowBuilder};

fn get_ui_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
        .join("ui")
}

fn mime_type(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase().as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "js" | "mjs" => "application/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        _ => "application/octet-stream",
    }
}

fn build_patches_bundle(ui_dir: &Path) -> String {
    let patches_dir = ui_dir.join("patches");
    let _ = fs::create_dir_all(&patches_dir);
    let mut files: Vec<PathBuf> = fs::read_dir(&patches_dir)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok().map(|x| x.path()))
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("js"))
        .collect();
    files.sort();

    let mut out = String::from("// Auto-loaded from ui/patches/\n");
    for path in files {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("patch.js");
        if let Ok(code) = fs::read_to_string(&path) {
            out.push_str(&format!(
                "\ntry {{\n  (() => {{\n{}\n  }})();\n  console.log('[Patch Loaded]', {:?});\n}} catch (e) {{\n  console.error('[Patch Error]', {:?}, e);\n}}\n",
                code, name, name
            ));
        }
    }
    out
}

fn send_resp(stream: &mut TcpStream, status: &str, ctype: &str, body: &[u8]) {
    let hdr = format!(
        "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        status, ctype, body.len()
    );
    let _ = stream.write_all(hdr.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

fn start_local_server(ui_dir: PathBuf) -> u16 {
    let _ = fs::create_dir_all(ui_dir.join("patches"));
    let listener = TcpListener::bind("127.0.0.1:18923")
        .or_else(|_| TcpListener::bind("127.0.0.1:0"))
        .expect("bind failed");
    let port = listener.local_addr().unwrap().port();

    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let dir = ui_dir.clone();
            thread::spawn(move || {
                let mut stream = stream;
                let mut buf = [0u8; 4096];
                let n = match stream.read(&mut buf) {
                    Ok(n) if n > 0 => n,
                    _ => return,
                };
                let req = String::from_utf8_lossy(&buf[..n]);
                let raw_path = req.lines().next().and_then(|l| l.split_whitespace().nth(1)).unwrap_or("/");
                let clean = raw_path.split('?').next().unwrap_or("/");

                if clean == "/__patches.js" {
                    let js = build_patches_bundle(&dir);
                    send_resp(&mut stream, "200 OK", "application/javascript; charset=utf-8", js.as_bytes());
                    return;
                }

                let rel = clean.trim_start_matches('/').replace("%20", " ");
                let rel = if rel.is_empty() { "index.html".to_string() } else { rel };
                if rel.contains("..") {
                    send_resp(&mut stream, "403 Forbidden", "text/plain", b"Forbidden");
                    return;
                }

                let file_path = dir.join(&rel);
                if let Ok(bytes) = fs::read(&file_path) {
                    send_resp(&mut stream, "200 OK", mime_type(&file_path), &bytes);
                } else if rel == "index.html" {
                    let tip = format!(
                        "<!doctype html><meta charset='utf-8'><body style='background:#0f1115;color:#e6e8ee;font-family:sans-serif;padding:40px'><h2>请放入前端界面文件</h2><p>将你的 <code>index.html</code> 放到以下目录后，按 <b>F5</b> 刷新即可：</p><pre style='background:#1e222b;padding:12px;border-radius:8px'>{}</pre></body>",
                        dir.display()
                    );
                    send_resp(&mut stream, "200 OK", "text/html; charset=utf-8", tip.as_bytes());
                } else {
                    send_resp(&mut stream, "404 Not Found", "text/plain", b"Not Found");
                }
            });
        }
    });
    port
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let port = start_local_server(get_ui_dir());
    let url = Url::parse(&format!("http://127.0.0.1:{}/index.html", port)).unwrap();

    tauri::Builder::default()
        .setup(move |app| {
            WebviewWindowBuilder::new(app, "main", WebviewUrl::External(url))
                .title("API 生图工作台")
                .inner_size(1380.0, 860.0)
                .build()?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
