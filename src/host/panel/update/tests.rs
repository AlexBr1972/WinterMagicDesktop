use super::*;

#[test]
fn tags_are_numeric_and_stable() {
    for t in [
        "1.2.3",
        "v1.2",
        "v01.2.3",
        "v1.0.0-rc1",
        "v1.2.+1",
        "v1.2.3/other",
        "v1.2.65536",
    ] {
        assert!(version(t).is_none());
    }
    assert!(version("v1.10.0") > version("v1.9.99"));
}

#[test]
fn only_stable_assets_with_a_matching_hash_are_accepted() {
    let sha = digest(b"abc").unwrap();
    assert_eq!(
        sha,
        "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    let json = format!(
        r#"{{"draft":false,"prerelease":false,"tag_name":"v2.0.0","assets":[{{"name":"WinterMagicDesktop.exe","state":"uploaded","size":3,"digest":"{sha}"}}]}}"#
    );
    assert!(metadata(json.replace("false", "true").as_bytes()).is_err());
    for bad in [
        json.replace(EXE, "other.exe"),
        json.replace(&sha, ""),
        json.replace(":3,", ":999999999,"),
    ] {
        assert!(metadata(bad.as_bytes()).unwrap().asset.is_none());
    }
    let release = metadata(json.as_bytes()).unwrap();
    assert!(Package::verify(release.tag, release.asset.unwrap(), b"abc".to_vec()).is_err());
    let mut data = fake_image();
    let good = digest(&data).unwrap();
    let asset = || Asset {
        size: 128,
        sha: good.clone(),
    };
    assert!(Package::verify("v2.0.0".into(), asset(), data.clone()).is_ok());
    data[100] = 1;
    assert!(Package::verify("v2.0.0".into(), asset(), data).is_err());
}

fn fake_image() -> Vec<u8> {
    let mut data = vec![0; 128];
    data[..2].copy_from_slice(b"MZ");
    data[60] = 64;
    data[64..70].copy_from_slice(b"PE\0\0\x64\x86");
    data
}

#[test]
fn only_a_newer_verified_release_can_be_queued_for_exit() {
    let data = fake_image();
    let release = |tag: &str| Release {
        tag: tag.into(),
        asset: Some(Asset {
            size: data.len(),
            sha: digest(&data).unwrap(),
        }),
    };
    let no_request = |_: &str, _: usize| -> Result<Vec<u8>> { panic!("Unexpected download") };
    let cancel = AtomicBool::new(false);
    let tag = "v65535.0.0";
    assert!(matches!(
        evaluate(release("v0.0.1"), true, &cancel, no_request),
        Ok(Outcome::Current)
    ));
    assert!(matches!(
        evaluate(release(tag), false, &cancel, no_request),
        Ok(Outcome::Available(_))
    ));
    assert!(matches!(
        evaluate(
            Release {
                tag: tag.into(),
                asset: None
            },
            true,
            &cancel,
            no_request
        ),
        Ok(Outcome::Unverified(_))
    ));
    assert!(matches!(
        evaluate(release(tag), true, &cancel, |_, _| Ok(vec![])),
        Ok(Outcome::Unverified(_))
    ));
    assert!(matches!(
        evaluate(release(tag), true, &cancel, |_, _| Ok(data.clone())),
        Ok(Outcome::Ready(_))
    ));
    cancel.store(true, Ordering::Relaxed);
    assert!(matches!(
        evaluate(release(tag), true, &cancel, no_request),
        Ok(Outcome::Available(_))
    ));
}

#[test]
fn no_automatic_network_by_default_and_disabling_discards_download() {
    let mut u = Updates::default();
    assert!(!u.tick(Settings::default()));
    assert!(u.job.is_none());
    u.package = Some(Package {
        tag: "v9.0.0".into(),
        data: vec![],
        sha: String::new(),
    });
    let flag = u.cancel.clone();
    u.reset();
    assert!(flag.load(Ordering::Relaxed));
    assert!(u.package.is_none());
}

#[test]
fn optional_public_release_check() -> Result<()> {
    if env::var_os("WINTERMAGIC_TEST_GITHUB").is_none() {
        return Ok(());
    }
    let release = metadata(&http::latest()?)?;
    let asset = release.asset.ok_or_else(invalid)?;
    println!("{}: {} bytes, {}", release.tag, asset.size, asset.sha);
    let data = http::asset(&release.tag, asset.size)?;
    Package::verify(release.tag, asset, data)?;
    Ok(())
}
