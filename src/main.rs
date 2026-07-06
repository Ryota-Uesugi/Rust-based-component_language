mod ast;
mod lexer;
mod parser;
mod runtime;
mod cli_commands;
mod script_loader;

use cli_commands::run_cli;
use runtime::HotRuntime;

use std::env;
use std::net::UdpSocket;
use std::sync::mpsc;
use std::thread;

fn start_trace_udp_thread(trace_rx: mpsc::Receiver<String>) {
    let target_addr = "127.0.0.1:9090";

    thread::spawn(move || {
        if let Ok(socket) = UdpSocket::bind("127.0.0.1:0") {
            println!(
                "📡 トレース送信用UDPスレッドを起動しました。Target: {}",
                target_addr
            );

            for trace_msg in trace_rx {
                if let Err(e) = socket.send_to(trace_msg.as_bytes(), target_addr) {
                    eprintln!("⚠️ [UDP Error] トレースの送信に失敗しました: {}", e);
                }
            }
        } else {
            println!("⚠️ [UDP Error] 送信用ソケットのバインドに失敗しました。");
        }
    });
}

fn main() {
    let args: Vec<String> = env::args().collect();

    let scripts_dir = if args.len() > 1 {
        args[1].clone()
    } else {
        "scripts".to_string()
    };

    let blueprint = script_loader::load_blueprint_from_scripts(&scripts_dir);

    let (trace_tx, trace_rx) = mpsc::channel::<String>();

    start_trace_udp_thread(trace_rx);

    let runtime = HotRuntime::new(blueprint, trace_tx);

    run_cli(runtime, scripts_dir);
}