use super::{Catalog, Contents, Fault, Registration, Reply};

#[test]
fn resolves_in_order_and_only_replaces_a_changed_revision() -> Result<(), Fault> {
    let catalog = Catalog::new(vec![
        Registration {
            id: "facts".into(),
            retraction_text: Some("Unchanged facts no longer apply.".into()),
        },
        Registration {
            id: "scope".into(),
            retraction_text: None,
        },
    ])?;
    let mut wave = catalog.open(&[]).ok_or(Fault::InvalidConfig)?;
    let state = |revision: &str, text: &str| Reply::Set {
        state: Contents {
            revision: revision.into(),
            text: text.into(),
        },
    };
    let first = wave.request(1)?.ok_or(Fault::CompletionOrder)?;
    assert_eq!(first.section, 0);
    let written = wave
        .accept(state("1", "First."), || "first".into())?
        .ok_or(Fault::CompletionOrder)?;
    assert_eq!(written.prior, None);
    assert_eq!(wave.request(1)?.ok_or(Fault::CompletionOrder)?.section, 1);
    assert!(wave.accept(Reply::Unchanged { failure: None }, String::new)?.is_none());
    assert!(wave.request(1)?.is_none());

    wave.restart();
    let first = wave.request(2)?.ok_or(Fault::CompletionOrder)?;
    assert_eq!(first.current.map(|current| current.text).as_deref(), Some("First."));
    assert!(
        wave.accept(state("1", "Changed result with the same revision."), String::new)?
            .is_none()
    );
    wave.restart();
    let updated = wave
        .accept(state("2", "Updated."), || "second".into())?
        .ok_or(Fault::CompletionOrder)?;
    assert_eq!(updated.prior.as_deref(), Some("first"));
    wave.restart();
    let retracted = wave
        .accept(Reply::Retract, || "retraction".into())?
        .ok_or(Fault::CompletionOrder)?;
    assert_eq!(retracted.prior.as_deref(), Some("second"));
    assert_eq!(retracted.text, "Unchanged facts no longer apply.");
    Ok(())
}
