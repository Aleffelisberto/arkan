//! Mostra os eventos do Pro Controller (modo Switch) como o Arkan os lê.
//! `ARKAN_PAD_LOG=1 cargo run --release -p arkan-pad --example pad-events`
fn main() {
    arkan_pad::spawn(|e| match e {
        arkan_pad::Event::Axis(a, v) if v.abs() < 0.5 && v != 0.0 => {
            let _ = a;
        }
        e => println!("{e:?}"),
    });
    std::thread::park();
}
