use krill::{DecodeError, Reading, decode};

#[test]
fn an_aldra_frame_is_read() {
    let frame = [0x8F, 0x2F, 0x0B, 0x90, 0x9A, 0x4F, 0x00, 0xD5, 0x07, 0x56, 0xC2, 0x36];
    let reading = Reading { temperature: Some(2130), humidity: Some(470), battery: Some(2960) };
    assert_eq!(decode("aldra", &frame), Some(Ok(reading)));
    assert_eq!(decode("aldra", &frame[1..]), Some(Err(DecodeError::Length)));
}

#[test]
fn an_unknown_device_is_none() {
    assert_eq!(decode("toaster", &[]), None);
}
