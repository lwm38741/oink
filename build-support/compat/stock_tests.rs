#[test]
fn mac_windows_custom_maps_both_sides_once_and_releases_after_a_live_edit() {
    use KeyCode as K;
    let (mut source, mut target) = fn_row_pair(K::LEFT_CTRL);
    let lite = oink_foundation::lite_transform::InputTransform::local_initial("macos");
    let mapping: InputTransform = serde_json::from_value(serde_json::to_value(lite).unwrap()).unwrap();
    let c = K::keyboard(0x06);
    for (from, to) in [
        (K::RIGHT_GUI, K::RIGHT_CTRL), // Quartz 0x36 can come from a remapped left Command.
        (K::LEFT_GUI, K::LEFT_CTRL),
        (K::LEFT_ALT, K::LEFT_GUI),
        (K::RIGHT_ALT, K::RIGHT_GUI),
        (K::LEFT_CTRL, K::LEFT_ALT),
        (K::RIGHT_CTRL, K::RIGHT_ALT),
        (K::LEFT_SHIFT, K::LEFT_SHIFT),
        (K::RIGHT_SHIFT, K::RIGHT_SHIFT),
    ] {
        source.set_input_transforms([(ME, mapping.clone())].into());
        target.set_input_transforms([(ME, mapping.clone())].into());
        for (code, down) in [(from, true), (c, true), (c, false)] {
            assert_eq!(physical(&mut source, code, down), Disposition::Swallow);
        }
        assert_eq!(
            relay_keys(&mut source, &mut target),
            [(to, true), (c, true), (c, false)]
        );
        target.set_input_transforms([(ME, InputTransform::default())].into());
        physical(&mut source, from, false);
        assert_eq!(relay_keys(&mut source, &mut target), [(to, false)]);
        assert!(target.key_refs.is_empty());
    }
}

#[test]
fn stock_custom_right_command_passthrough_and_repaired_table() {
    use KeyCode as K;
    let (mut source, mut target) = fn_row_pair(K::LEFT_CTRL);
    let mut legacy = InputTransform::initial("macos");
    legacy.windows.keyboard = custom(K::LEFT_GUI, K::LEFT_CTRL);
    let mut repaired: oink_foundation::lite_transform::InputTransform =
        serde_json::from_value(serde_json::to_value(&legacy).unwrap()).unwrap();
    assert!(repaired.upgrade_mac_windows());
    let migrated: InputTransform = serde_json::from_value(serde_json::to_value(repaired).unwrap()).unwrap();
    for (map, expected) in [(legacy, K::RIGHT_GUI), (migrated, K::RIGHT_CTRL)] {
        source.set_input_transforms([(ME, map.clone())].into());
        target.set_input_transforms([(ME, map)].into());
        physical(&mut source, K::RIGHT_GUI, true);
        physical(&mut source, K::RIGHT_GUI, false);
        assert_eq!(
            relay_keys(&mut source, &mut target),
            [(expected, true), (expected, false)]
        );
        assert!(target.key_refs.is_empty());
    }
}
