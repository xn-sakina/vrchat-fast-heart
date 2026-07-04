use std::net::UdpSocket;

use rosc::{decoder, OscPacket};

fn main() -> anyhow::Result<()> {
    let bind = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "127.0.0.1:9000".to_owned());
    let socket = UdpSocket::bind(&bind)?;
    println!("OSC test server listening on {bind}");
    println!("Send the app to host=127.0.0.1 port=9000 path=/avatar/parameters/HeartRate");

    let mut buffer = [0u8; 2048];
    loop {
        let (len, from) = socket.recv_from(&mut buffer)?;
        match decoder::decode_udp(&buffer[..len]) {
            Ok((_remaining, packet)) => print_packet(from, packet),
            Err(error) => eprintln!("failed to decode OSC packet from {from}: {error}"),
        }
    }
}

fn print_packet(from: std::net::SocketAddr, packet: OscPacket) {
    match packet {
        OscPacket::Message(message) => {
            println!("{from} {} {:?}", message.addr, message.args);
        }
        OscPacket::Bundle(bundle) => {
            println!("{from} bundle timetag={:?}", bundle.timetag);
            for packet in bundle.content {
                print_packet(from, packet);
            }
        }
    }
}
