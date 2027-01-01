//! Keep this process-wide count independent of tests running in parallel.

mod node;

#[test]
fn dropping_fixtures_releases_their_descriptors() {
    let descriptors = || std::fs::read_dir("/dev/fd").unwrap().map(Result::unwrap).count();
    let before = descriptors();
    for _ in 0..3 {
        drop(node::Node::new(node::A));
        drop(node::daemon::T::new());
    }
    assert_eq!(descriptors(), before);
}
