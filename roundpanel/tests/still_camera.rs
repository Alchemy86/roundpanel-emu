//! Keeping last frame's backdrop changes no pixel, and saves the work.

#[path = "../examples/common/keptview.rs"]
mod keptview;

use keptview::KeptView;
use roundpanel::Frame;

#[test]
fn a_kept_frame_is_the_frame_worked_out_again() {
    let (mut kept, mut fresh) = (KeptView::default(), KeptView::default());
    fresh.keeping = false;
    let (mut a, mut b) = (Frame::new(), Frame::new());
    let angles = [0, 0, 0, 37, 37, 400, 400, 400, 4095, 4095];
    let mut copied_frames = 0;
    for (tick, &angle) in angles.iter().enumerate() {
        let wk = kept.draw(&mut a, angle, tick as u32);
        let wf = fresh.draw(&mut b, angle, tick as u32);
        assert_eq!(a.as_rgb8(), b.as_rgb8(), "frame {tick}, angle {angle}");
        assert!(wf.shaded > 100_000);
        if wk.shaded == 0 {
            copied_frames += 1;
            assert!(wk.copied < wf.shaded / 4);
        }
    }
    assert_eq!(copied_frames, 6, "every repeat of an angle is kept");
}
