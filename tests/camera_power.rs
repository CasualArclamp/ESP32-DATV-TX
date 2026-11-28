//! Camera picture size (issue 1: a C922 gave 4:3) and the power setting (issue 2).
use datv_tx::plan::{amp_for_db, auto_amp, db_for_amp};
use datv_tx::prefs::{apply_args, default_config};
use datv_tx::source::{encode_plan, parse_camera_modes, pick_camera_mode, MediaConfig, SourceKind};

/// Part of `ffmpeg -list_options true -f dshow -i video="C922 Pro Stream Webcam"`, in the
/// layout of FFmpeg's dshow device: YUYV first, slow at the large sizes, MJPEG at 30 fps.
const C922: &str = r#"[dshow @ 0000] DirectShow video device options (from video devices)
[dshow @ 0000]  Pin "Capture" (alternative pin name "0")
[dshow @ 0000]   pixel_format=yuyv422  min s=640x480 fps=5 max s=640x480 fps=30
[dshow @ 0000]   pixel_format=yuyv422  min s=640x360 fps=5 max s=640x360 fps=30
[dshow @ 0000]   pixel_format=yuyv422  min s=1280x720 fps=5 max s=1280x720 fps=10
[dshow @ 0000]   pixel_format=yuyv422  min s=1920x1080 fps=5 max s=1920x1080 fps=5
[dshow @ 0000]   vcodec=mjpeg  min s=640x480 fps=5 max s=640x480 fps=30
[dshow @ 0000]   vcodec=mjpeg  min s=1280x720 fps=5 max s=1280x720 fps=30
[dshow @ 0000]   vcodec=mjpeg  min s=1920x1080 fps=5 max s=1920x1080 fps=30
[dshow @ 0000]   vcodec=mjpeg  min s=864x480 fps=5 max s=864x480 fps=30
"#;

const FOUR_BY_THREE: &str = "[dshow @ 0]   pixel_format=yuyv422  min s=640x480 fps=5 max s=640x480 fps=30\n";

fn installed() -> Vec<String> {
    vec!["libx264".into(), "mp2".into()]
}

fn camera(modes: &str) -> MediaConfig {
    MediaConfig {
        source: SourceKind::Camera,
        camera: "C922 Pro Stream Webcam".into(),
        camera_modes: parse_camera_modes(modes),
        ..MediaConfig::default()
    }
}

fn arg_after<'a>(a: &'a [String], k: &str) -> Option<&'a str> {
    a.iter().position(|x| x == k).map(|i| a[i + 1].as_str())
}

#[test]
fn modes_keep_the_fastest_format_for_each_size() {
    let m = parse_camera_modes(C922);
    assert_eq!(m.len(), 5);
    let hd = m.iter().find(|x| x.w == 1280).unwrap();
    assert_eq!((hd.h, hd.fps), (720, 30.0));
    assert_eq!(hd.format, ("vcodec".to_string(), "mjpeg".to_string()));
    let small = m.iter().find(|x| x.w == 640 && x.h == 360).unwrap();
    assert_eq!(small.format.1, "yuyv422");
}

#[test]
fn picks_a_16_9_size_that_gives_the_frame_rate() {
    let m = parse_camera_modes(C922);
    let p = |w, fps| pick_camera_mode(&m, w, fps).map(|c| (c.w, c.h));
    assert_eq!(p(640, 25), Some((640, 360)));
    assert_eq!(p(320, 15), Some((640, 360)));
    assert_eq!(p(800, 25), Some((864, 480)));
    assert_eq!(p(1280, 30), Some((1280, 720)));
    assert_eq!(p(1920, 60), Some((1920, 1080)), "none gives 60 fps: the smallest wide enough");
    assert_eq!(pick_camera_mode(&parse_camera_modes(FOUR_BY_THREE), 640, 25), None);
}

#[test]
fn camera_is_asked_for_16_9_and_cut_to_16_9() {
    let mut m = camera(C922);
    m.width = 1280;
    let ep = encode_plan(&m, 1_000_000.0, &installed()).unwrap();
    let a = &ep.args;
    assert_eq!(arg_after(a, "-vcodec"), Some("mjpeg"));
    assert_eq!(arg_after(a, "-video_size"), Some("1280x720"));
    // the size options go before the input they are for
    assert!(a.iter().position(|x| x == "-video_size") < a.iter().position(|x| x == "-i"));
    assert!(arg_after(a, "-vf").unwrap().starts_with("crop=iw:min(ih\\,trunc(iw*9/32)*2),scale=1280:-2"));
}

#[test]
fn camera_without_16_9_is_only_cut() {
    let ep = encode_plan(&camera(FOUR_BY_THREE), 1_000_000.0, &installed()).unwrap();
    assert_eq!(arg_after(&ep.args, "-video_size"), None);
    assert!(arg_after(&ep.args, "-vf").unwrap().starts_with("crop="));
}

#[test]
fn power_in_db_gives_the_amplitude() {
    assert_eq!(amp_for_db("qpsk", 0.0), 0, "0 dB is the automatic amplitude");
    assert_eq!(amp_for_db("qpsk", -6.0), 150);
    assert_eq!(amp_for_db("qpsk", -20.0), 30);
    assert_eq!(amp_for_db("8psk", -20.0), 42);
    assert_eq!(amp_for_db("qpsk", -80.0), 1);
    assert_eq!(db_for_amp("qpsk", 0), 0.0);
    assert!((db_for_amp("qpsk", 30) + 20.0).abs() < 1e-9);
    assert_eq!(auto_amp("16apsk"), 420);
}

#[test]
fn power_option_follows_the_modulation() {
    let mut c = default_config();
    let args: Vec<String> =
        ["--power", "-20", "--dvbs2", "--mod", "8psk"].iter().map(|s| s.to_string()).collect();
    apply_args(&mut c, &args).unwrap();
    assert_eq!(c.rf.amp, 42);
    assert!(apply_args(&mut c, &["--power".to_string(), "3".to_string()]).is_err());
}
