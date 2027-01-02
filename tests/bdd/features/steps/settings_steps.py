"""Thin step definitions for the multi-window Settings surface, i18n auditing, and WebDAV sync."""

from __future__ import annotations

from behave import then, when


@when("I open the Settings window")
def step_open_settings(context) -> None:
    context.world.launcher.open_settings()


@when("I open Settings tab {string}")
def step_open_settings_tab(context, tab: str) -> None:
    context.world.settings.select_tab(tab)


@when("I switch Settings theme to {string}")
def step_switch_theme(context, mode: str) -> None:
    context.world.settings.set_theme(mode)


@when("I switch Settings language to {string}")
def step_switch_language(context, lang: str) -> None:
    context.world.settings.set_language(lang)


@when("I toggle Vim mode in Settings")
def step_toggle_vim_mode(context) -> None:
    context.world.settings.toggle_vim_mode()


@when("I close Settings via Escape")
def step_close_settings_escape(context) -> None:
    context.world.settings.close_via_escape()


@when("I toggle plugin {string} OFF and back ON")
def step_toggle_plugin_round_trip(context, name: str) -> None:
    context.world.settings.toggle_plugin(name, expected_enabled=False)
    context.world.settings.toggle_plugin(name, expected_enabled=True)


@when("I delete mark slot {string} in Settings")
def step_delete_mark_in_settings(context, slot: str) -> None:
    context.world.settings.delete_mark(slot)


@when("I configure WebDAV sync in Settings")
def step_configure_webdav(context) -> None:
    context.world.configure_webdav_in_settings()


@when("I push WebDAV config")
def step_push_webdav(context) -> None:
    context.world.settings.push_webdav()


@when("I pull WebDAV config")
def step_pull_webdav(context) -> None:
    context.world.settings.pull_webdav()


@then("the Settings window shows text {string}")
def step_settings_shows_text(context, text: str) -> None:
    context.world.settings.wait_for_text(text)


@then("no visible UI window contains broken i18n keys")
def step_no_broken_i18n_keys(context) -> None:
    context.world.assert_no_broken_i18n()


@then("the Settings window is closed and the launcher is ready")
def step_settings_closed_launcher_ready(context) -> None:
    context.world.settings.wait_closed()
    context.world.launcher.wait_for_node("spark-query")


@then("Settings permission {string} has status {string}")
def step_settings_permission_status(context, title: str, expected_status: str) -> None:
    context.world.wait_settings_permission(title, expected_status)


@then("Settings marks list shows slots {string}")
def step_settings_marks_slots(context, slots: str) -> None:
    context.world.wait_settings_marks([part.strip() for part in slots.split(",") if part.strip()])


@then("the mock WebDAV server receives a config PUT")
def step_mock_webdav_put(context) -> None:
    context.world.wait_for_webdav_put()


@then("the WebDAV password never appears in any visible UI text")
def step_webdav_password_not_rendered(context) -> None:
    context.world.assert_secret_never_rendered(context.world.webdav_secret)


@then("preference {string} is persisted as {string}")
def step_preference_persisted(context, key: str, expected: str) -> None:
    context.world.wait_preference(key, expected)
