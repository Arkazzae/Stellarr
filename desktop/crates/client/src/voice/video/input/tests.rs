use super::*;

/// The words FFmpeg is given for a file that begins with `head`.
fn words(head: &[u8], from: Option<f64>) -> String {
    let mut cmd = Command::new("ffmpeg");
    Input::Memory(head.into())
        .open(from)
        .unwrap()
        .name(&mut cmd);
    let words = cmd.get_args().map(|a| a.to_str().unwrap().to_owned());
    words.collect::<Vec<_>>().join(" ")
}
#[test]
fn a_file_in_memory_is_named_by_the_pipe_alone() {
    let film = b"\x1a\x45\xdf\xa3";
    let name = "-protocol_whitelist pipe -i pipe:0";
    assert_eq!(words(film, None), name);
    assert_eq!(words(film, Some(0.)), name);
    assert_eq!(words(film, Some(90.)), format!("{name} -ss 90.000"));
    let phone = b"\0\0\0\x0cftypisom";
    assert_eq!(words(phone, Some(5.)), format!("{name} -ss 5.000"));
    assert_eq!(words(phone, Some(90.)), format!("-ss 90.000 {name}"));
}
