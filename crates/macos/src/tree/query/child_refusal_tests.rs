use super::*;

fn refused() -> ChildRead {
    let mut status = ChildReadStatus::default();
    status.health.native_read_failures = 1;
    ChildRead {
        elements: Vec::new(),
        total_count: 1,
        complete: false,
        source_availability: ChildSourceAvailability::Available,
        prefix_certain: false,
        status,
    }
}

fn settled(mut spoil: impl FnMut(usize, &mut ChildRead)) -> ChildRead {
    let mut attempt = 0;
    settle_refused(read_resilient(
        &["AXChildren"],
        std::time::Instant::now() + std::time::Duration::from_secs(60),
        |_| {
            attempt += 1;
            let mut read = refused();
            spoil(attempt, &mut read);
            read
        },
    ))
}

fn assert_incomplete(read: &ChildRead, case: &str) {
    assert!(!read.complete, "{case}");
    assert!(!read.prefix_certain, "{case}");
    assert_eq!(read.total_count, 1, "{case}");
}

#[test]
fn a_list_refused_on_every_attempt_settles_as_no_readable_children() {
    let read = settled(|_, _| {});
    assert!(read.complete);
    assert!(read.prefix_certain);
    assert!(!read.truncated());
    assert_eq!(
        read.source_availability,
        ChildSourceAvailability::Unavailable
    );
    assert_eq!(read.status.health.native_read_failures, 3);
}

type Spoil = fn(&mut ChildReadStatus);

#[test]
fn any_sign_that_children_may_still_exist_keeps_the_read_incomplete() {
    let cases: [(&str, Spoil); 6] = [
        ("cannot complete", |status| {
            status.health.cannot_complete = 1
        }),
        ("deadline", |status| status.health.deadline_exhausted = 1),
        ("vanished element", |status| status.invalid_element = true),
        ("permission", |status| status.api_disabled = true),
        ("moving list", |status| status.count_changed = true),
        ("stalled cursor", |status| status.cursor_stalled = true),
    ];
    for (case, spoil) in cases {
        for at in 1..=3 {
            let read = settled(|attempt, read| {
                if attempt == at {
                    spoil(&mut read.status);
                }
            });
            assert_incomplete(&read, case);
        }
    }
}

#[test]
fn an_attempt_without_a_refusal_keeps_the_read_incomplete() {
    for at in 1..=3 {
        let read = settled(|attempt, read| {
            if attempt == at {
                read.status.health.native_read_failures = 0;
            }
        });
        assert_incomplete(&read, "one attempt was not refused");
    }
}

#[test]
fn a_refusal_cut_short_by_the_deadline_stays_incomplete() {
    let read = settle_refused(read_resilient(
        &["AXChildren"],
        std::time::Instant::now(),
        |_| refused(),
    ));
    assert_incomplete(&read, "one attempt");
}

#[test]
fn a_list_that_opens_up_on_the_last_attempt_keeps_its_children() {
    let read = settled(|attempt, read| {
        if attempt == 3 {
            *read = refused();
            read.elements = vec![crate::tree::AXElement(std::ptr::null_mut())];
            read.complete = true;
            read.prefix_certain = true;
            read.status = ChildReadStatus::default();
        }
    });
    assert!(read.complete);
    assert_eq!(read.total_count, 1);
    assert_eq!(read.elements.len(), 1);
}

#[test]
fn children_that_were_read_are_never_dropped_by_a_refusal() {
    let read = settled(|_, read| {
        read.elements = vec![crate::tree::AXElement(std::ptr::null_mut())];
        read.total_count = 2;
    });
    assert!(!read.complete);
    assert_eq!(read.elements.len(), 1);
    assert_eq!(read.total_count, 2);
}

fn refused_twice() -> ChildRead {
    let mut read = refused();
    read.status.health.native_read_failures = 2;
    read.total_count = 4;
    read
}

#[test]
fn one_attempt_with_three_failures_is_one_refusal() {
    let mut reads = 0;
    let read = settle_refused(read_resilient(
        &["AXChildren", "AXChildrenInNavigationOrder"],
        std::time::Instant::now(),
        |attribute| {
            reads += 1;
            let mut read = refused_twice();
            if attribute == "AXChildren" {
                read.total_count = 0;
                read.source_availability = ChildSourceAvailability::Unknown;
            } else {
                read.status.health.native_read_failures = 1;
            }
            read
        },
    ));
    assert_eq!(reads, 2);
    assert_eq!(read.status.health.native_read_failures, 3);
    assert_eq!(read.status.refused_attempts, 1);
    assert!(!read.complete);
    assert_eq!(read.total_count, 4);
}

#[test]
fn two_of_three_attempts_with_several_failures_each_are_not_every_attempt() {
    let mut reads = 0;
    let read = settle_refused(read_resilient(
        &["AXChildren"],
        std::time::Instant::now() + std::time::Duration::from_millis(400),
        |_| {
            reads += 1;
            if reads == 2 {
                std::thread::sleep(std::time::Duration::from_millis(450));
            }
            refused_twice()
        },
    ));
    assert_eq!(reads, 2);
    assert_eq!(read.status.refused_attempts, 2);
    assert!(!read.complete);
    assert_eq!(read.total_count, 4);
}

#[test]
fn three_attempts_with_several_failures_each_still_settle() {
    let read = settled(|_, read| *read = refused_twice());
    assert_eq!(read.status.refused_attempts, 3);
    assert!(read.complete);
    assert_eq!(read.total_count, 0);
}
