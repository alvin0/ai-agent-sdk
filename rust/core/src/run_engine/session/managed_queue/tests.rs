use super::{AdmissionKind, Fault, ManagedQueue, Status};

#[test]
fn a_failed_producer_releases_dependents_by_identity() -> Result<(), Fault> {
    let mut roster = ManagedQueue::new(1, 4)?;
    let first = roster.admit("producer".into(), &[], AdmissionKind::Direct)?;
    assert_eq!(roster.dispatch()?, [first]);
    let dependent = roster.admit("consumer".into(), &["producer".into()], AdmissionKind::Queued)?;
    assert!(roster.dispatch()?.is_empty());
    roster.settle(first, Status::Failed)?;
    roster.remove_address(first)?;
    let blocked = roster.admit("producer".into(), &[], AdmissionKind::Direct);
    assert!(matches!(blocked, Err(Fault::Capacity { queue_ahead: true, .. })));
    let replacement = roster.admit("producer".into(), &[], AdmissionKind::Queued)?;
    assert_ne!(first, replacement);
    assert_eq!(roster.dispatch()?, [dependent]);
    roster.settle(dependent, Status::Completed)?;
    assert_eq!(roster.dispatch()?, [replacement]);
    Ok(())
}
#[test]
fn replacing_work_drops_its_old_prerequisite_but_preserves_its_dependents() -> Result<(), Fault> {
    let mut queue = ManagedQueue::new(2, 3)?;
    let producer = queue.admit("producer".into(), &[], AdmissionKind::Direct)?;
    let replaced = queue.admit("replace".into(), &["producer".into()], AdmissionKind::Direct)?;
    let consumer = queue.admit("consumer".into(), &["replace".into()], AdmissionKind::Queued)?;
    assert_eq!(queue.dispatch()?, [producer]);
    queue.redirect(replaced)?;
    assert_eq!(queue.dispatch()?, [replaced]);
    queue.redirect(replaced)?;
    queue.settle(producer, Status::Completed)?;
    assert_eq!(queue.dispatch()?, [replaced]);
    assert!(queue.dispatch()?.is_empty());
    queue.settle(replaced, Status::Completed)?;
    assert_eq!(queue.dispatch()?, [consumer]);
    Ok(())
}
