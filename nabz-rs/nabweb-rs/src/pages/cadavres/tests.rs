use super::*;
use crate::app::tests::{TestApp, body_text};
use crate::pages::messages::Waiting;

#[test]
fn styles_checked_in_the_form() {
    let form = |fields: &[(&str, &str)]| -> HashMap<String, String> {
        fields
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect()
    };
    assert_eq!(
        checked_styles(&form(&[
            ("style_ad", "true"),
            ("style_classic", "true"),
            ("style_fact", "false"),
            ("style_haiku", "true"),
        ])),
        [Style::Classic, Style::Ad]
    );
    assert_eq!(checked_styles(&form(&[])), []);
}

#[test]
fn messages_in_both_languages() {
    for maker in [
        VoiceMaker::Server,
        VoiceMaker::Rabbit,
        VoiceMaker::Nobody(Waiting::Missing),
    ] {
        for answer in [
            Some((Outcome::Said, Some("Le chat ronfle.".to_owned()))),
            Some((Outcome::Unready, None)),
            Some((Outcome::Asleep, None)),
            None,
        ] {
            let french = message(Lang::French, answer.clone(), maker).text;
            let english = message(Lang::English, answer.clone(), maker).text;
            assert_ne!(french, english, "{answer:?} {maker:?}");
        }
    }
    // The sentence said, written.
    let said = Some((Outcome::Said, Some("Le chat ronfle.".to_owned())));
    assert_eq!(
        message(Lang::French, said, VoiceMaker::Server).text,
        "Le lapin dit : « Le chat ronfle. »"
    );
    // A sentence not ready: when, by who prepares the voices.
    let unready = |maker| message(Lang::English, Some((Outcome::Unready, None)), maker).text;
    assert!(unready(VoiceMaker::Server).contains("few minutes"));
    assert!(unready(VoiceMaker::Rabbit).contains("tomorrow"));
    assert!(unready(VoiceMaker::Nobody(Waiting::Missing)).starts_with("Rabbit's voice:"));
    // Each style has its words, translated.
    for style in Style::ALL {
        let (label, example) = style_words(style);
        assert_ne!(Lang::French.t(label), label, "{style:?}");
        assert_ne!(Lang::French.t(example), example, "{style:?}");
    }
}

/// A connection of its own, as nabz has.
async fn nabz_side(test: &TestApp) -> anyhow::Result<Client> {
    let (db, connection) =
        tokio_postgres::connect(&test.app.settings.database, tokio_postgres::NoTls).await?;
    tokio::spawn(connection);
    Ok(db)
}

#[tokio::test]
#[ignore = "needs PostgreSQL: test-web.sh"]
async fn carte_des_cadavres() -> anyhow::Result<()> {
    let test = TestApp::with_database(|_| {}).await?;
    let card = body_text(test.get("/nabcadavred/settings").await?).await?;
    // Off by default, every style checked, once a day, an example.
    assert!(card.contains("data-bool data-autosave>"), "{card}");
    for style in Style::ALL {
        assert!(
            card.contains(&format!("name=\"style_{}\" data-bool checked>", style.id())),
            "{card}"
        );
    }
    assert!(card.contains("<option value=\"1\" selected>"), "{card}");
    assert!(
        card.contains("<em>") && !card.contains("<em></em>"),
        "{card}"
    );
    // Nobody prepares the voices here: greyed, the state of the voice said.
    assert!(
        card.contains("<fieldset class=\"bare\" disabled>"),
        "{card}"
    );
    assert!(card.contains("id=\"nabcadavredVoice\""), "{card}");
    assert!(
        card.contains("aria-describedby=\"nabcadavredWhen nabcadavredVoice\""),
        "{card}"
    );
    let refused = test
        .post_form("/nabcadavred/settings", &[("action", "now")])
        .await?;
    assert_eq!(refused.status(), StatusCode::CONFLICT);
    let card = body_text(
        test.post_form("/nabcadavred/settings", &[("enabled", "true")])
            .await?,
    )
    .await?;
    assert!(card.contains("data-bool data-autosave checked>"), "{card}");
    let missing = test.post_form("/nabcadavred/settings", &[]).await?;
    assert_eq!(missing.status(), StatusCode::BAD_REQUEST);
    let unknown = test
        .post_form("/nabcadavred/settings", &[("action", "dance")])
        .await?;
    assert_eq!(unknown.status(), StatusCode::BAD_REQUEST);

    // The settings: two a day, the small ads alone; none, or out of range,
    // refused.
    let card = body_text(
        test.post_form(
            "/nabcadavred/settings",
            &[
                ("action", "save"),
                ("frequency", "2"),
                ("style_ad", "true"),
                ("style_classic", "false"),
            ],
        )
        .await?,
    )
    .await?;
    assert!(card.contains("<option value=\"2\" selected>"), "{card}");
    assert!(
        card.contains("name=\"style_ad\" data-bool checked>"),
        "{card}"
    );
    assert!(card.contains("name=\"style_classic\" data-bool>"), "{card}");
    for fields in [
        &[("action", "save"), ("frequency", "2")][..],
        &[("action", "save"), ("frequency", "7"), ("style_ad", "true")],
        &[("action", "save"), ("frequency", "x"), ("style_ad", "true")],
    ] {
        let refused = test.post_form("/nabcadavred/settings", fields).await?;
        assert_eq!(refused.status(), StatusCode::BAD_REQUEST, "{fields:?}");
    }

    // The names: added once, the bad ones refused, removed.
    let card = body_text(
        test.post_form(
            "/nabcadavred/settings",
            &[("action", "add"), ("name", " Jean-Pierre ")],
        )
        .await?,
    )
    .await?;
    assert!(card.contains(">Jean-Pierre</span>"), "{card}");
    test.post_form(
        "/nabcadavred/settings",
        &[("action", "add"), ("name", "Jean-Pierre")],
    )
    .await?;
    for bad in ["", "<b>", "R2D2", "Иван", &"a".repeat(MAX_NAME + 1)] {
        let refused = test
            .post_form("/nabcadavred/settings", &[("action", "add"), ("name", bad)])
            .await?;
        assert_eq!(refused.status(), StatusCode::BAD_REQUEST, "{bad}");
        assert!(
            body_text(refused).await?.contains("30 caractères au plus"),
            "{bad}"
        );
    }
    let nabz = nabz_side(&test).await?;
    let names: Vec<(i32, String)> = nabz
        .query("SELECT id, name FROM nabcadavred_name", &[])
        .await?
        .iter()
        .map(|row| Ok((row.try_get(0)?, row.try_get(1)?)))
        .collect::<Result<_, tokio_postgres::Error>>()?;
    assert_eq!(names.len(), 1);
    let card = body_text(
        test.post_form(
            "/nabcadavred/settings",
            &[("action", "delete"), ("id", &names[0].0.to_string())],
        )
        .await?,
    )
    .await?;
    assert!(!card.contains("Jean-Pierre"), "{card}");
    // The list full: 29 names, then ten added at once (two tabs), one only
    // kept.
    for index in 0..MAX_NAMES - 1 {
        nabz.execute(
            "INSERT INTO nabcadavred_name (name) VALUES ($1)",
            &[&format!("Nom{}", char::from(b'a' + u8::try_from(index)?))],
        )
        .await?;
    }
    let adding = (0..10).map(|index| {
        let name = format!("Zoé{}", char::from(b'a' + index));
        let test = &test;
        async move {
            test.post_form(
                "/nabcadavred/settings",
                &[("action", "add"), ("name", &name)],
            )
            .await
        }
    });
    let answers = futures_util::future::join_all(adding).await;
    let added = answers
        .iter()
        .filter(|answer| {
            answer
                .as_ref()
                .is_ok_and(|answer| answer.status() == StatusCode::OK)
        })
        .count();
    assert_eq!(added, 1);
    let count: i64 = nabz
        .query_one("SELECT count(*) FROM nabcadavred_name", &[])
        .await?
        .try_get(0)?;
    assert_eq!(usize::try_from(count)?, MAX_NAMES);
    let card = body_text(test.get("/nabcadavred/settings").await?).await?;
    assert!(!card.contains("id=\"nabcadavredName\""), "{card}");
    let full = test
        .post_form(
            "/nabcadavred/settings",
            &[("action", "add"), ("name", "Zoé")],
        )
        .await?;
    assert_eq!(full.status(), StatusCode::CONFLICT);
    let another = test
        .post_form("/nabcadavred/settings", &[("action", "example")])
        .await?;
    assert_eq!(another.status(), StatusCode::OK);
    Ok(())
}

/// « Say one now »: the card asks, nabz (here, a task) answers, the card
/// writes the sentence said.
#[tokio::test]
#[ignore = "needs PostgreSQL: test-web.sh"]
async fn carte_demande_une_phrase() -> anyhow::Result<()> {
    let test = TestApp::with_database(|_| {}).await?;
    test.post_form("/nabcadavred/settings", &[("enabled", "true")])
        .await?;
    let nabz = nabz_side(&test).await?;
    let answering = tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_millis(100)).await;
            let asked: Option<jiff::Timestamp> = nabz
                .query_one("SELECT asked_at FROM nabcadavred_config", &[])
                .await?
                .try_get(0)?;
            if let Some(asked) = asked {
                nabz.execute(
                    "UPDATE nabcadavred_config SET answered_at = $1, outcome = 'said', \
                     said_text = 'Le chat ronfle.'",
                    &[&asked],
                )
                .await?;
                return anyhow::Ok(());
            }
        }
    });
    let card = body_text(
        test.post_form("/nabcadavred/settings", &[("action", "now")])
            .await?,
    )
    .await?;
    answering.await??;
    assert!(card.contains("data-card-message"), "{card}");
    assert!(
        card.contains("Le lapin dit : « Le chat ronfle. »"),
        "{card}"
    );
    Ok(())
}
