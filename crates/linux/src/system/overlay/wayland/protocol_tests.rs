use super::*;
use std::io::{Read, Write};

#[test]
fn an_empty_wayland_read_preserves_the_pending_sync_but_disconnect_fails() {
    let (client, mut compositor) = UnixStream::pair().unwrap();
    client.set_nonblocking(true).unwrap();
    let conn = Connection::from_socket(client).unwrap();
    let queue = conn.new_event_queue();
    let mut desktop = Desktop {
        conn,
        qh: queue.handle(),
        queue,
        state: State::default(),
    };
    let callback = desktop.conn.display().sync(&desktop.qh, ());
    desktop.flush().unwrap();
    desktop
        .receive()
        .expect("a pending callback may not yet be readable");
    assert!(!desktop.state.synced);

    compositor
        .set_read_timeout(Some(Duration::from_secs(1)))
        .unwrap();
    let mut request = [0; 12];
    compositor.read_exact(&mut request).unwrap();
    let id = callback.id().protocol_id();
    assert_eq!(request[8..], id.to_ne_bytes());
    let callback_done = [id, 12 << 16, 1].map(u32::to_ne_bytes);
    compositor.write_all(callback_done.as_flattened()).unwrap();
    desktop.receive().unwrap();
    assert!(desktop.state.synced);

    drop(compositor);
    assert!(desktop.receive().is_err());
}
