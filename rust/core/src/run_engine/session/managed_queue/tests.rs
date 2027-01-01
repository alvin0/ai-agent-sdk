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

#[test]
fn an_expired_close_frees_capacity_once_but_retains_names_and_dependencies_until_idle() -> Result<(), Fault> {
    let mut queue = ManagedQueue::new(1, 4)?;
    let first = queue.admit("alpha".into(), &[], AdmissionKind::Direct)?;
    assert_eq!(queue.dispatch()?, [first]);
    let waiting = queue.admit("after".into(), &["alpha".into()], AdmissionKind::Queued)?;
    let next = queue.admit("beta".into(), &[], AdmissionKind::Queued)?;
    assert!(queue.drain(first)?);
    assert!(!queue.drain(first)?);
    assert!(queue.draining(first));
    assert_eq!(queue.lookup("alpha"), Some(first));
    assert_eq!(queue.dispatch()?, [next]);
    queue.settle(first, Status::Closed)?;
    queue.remove_address(first)?;
    assert_eq!(queue.lookup("alpha"), None);
    assert!(queue.dispatch()?.is_empty());
    queue.settle(next, Status::Completed)?;
    assert_eq!(queue.dispatch()?, [waiting]);
    Ok(())
}
