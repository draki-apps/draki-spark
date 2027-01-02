"""Thin step definitions for fixture setup, Spark launch, and shared launcher assertions."""

from __future__ import annotations

from behave import given, then, when


@given("a clean Spark fixture")
def step_clean_fixture(context) -> None:
    context.world.presets.mark_onboarding_done()


@given("a fixture with desktop apps and workspace files")
def step_fixture_apps_and_files(context) -> None:
    context.world.presets.seed_core_apps_and_workspace()


@given("a browseable workspace with a docs folder and source files")
def step_fixture_browse_workspace(context) -> None:
    context.world.presets.seed_browse_workspace()


@given("a Live Grep workspace with mixed-case Rust needles")
def step_fixture_live_grep_workspace(context) -> None:
    context.world.presets.seed_live_grep_workspace()


@given("a directory ring workspace with Cargo manifest and Rust sources")
def step_fixture_directory_ring_workspace(context) -> None:
    context.world.presets.seed_directory_ring_workspace()


@given("a non-Vim fixture with seeded clipboard and workspace notes")
def step_fixture_non_vim_clipboard_workspace(context) -> None:
    context.world.presets.seed_non_vim_clipboard_and_workspace()


@given("a fixture with multiline clipboard and template snippet previews")
def step_fixture_rich_non_file_previews(context) -> None:
    context.world.presets.seed_rich_non_file_previews()


@given("a fixture with seeded clipboard entries:")
def step_fixture_clipboard(context) -> None:
    entries = [row["entry"] for row in context.table] if context.table else []
    context.world.presets.seed_clipboard_entries(entries)


@given("a Vim-enabled workspace with a nested folder and source file")
def step_fixture_vim_workspace(context) -> None:
    context.world.presets.seed_vim_browse_workspace()


@given("a Vim-enabled workspace with a seeded mark on slot {string}")
def step_fixture_marks_workspace(context, slot: str) -> None:
    context.world.presets.seed_marks_workspace(slot)


@given("a fixture with DevOps exec stubs and isolated kubeconfig")
def step_fixture_devops(context) -> None:
    context.world.presets.seed_devops_exec_stubs()


@given("a fixture with browser tabs, snippets, and quicklinks")
def step_fixture_browser_snippets_quicklinks(context) -> None:
    context.world.presets.seed_browser_snippets_quicklinks()


@given("a macOS fixture with OS System stubs and granted Accessibility")
def step_fixture_macos_system_ax(context) -> None:
    context.world.presets.seed_os_system_and_ax_macos()


@given("a macOS fixture with missing Accessibility permission")
def step_fixture_macos_missing_ax(context) -> None:
    context.world.presets.seed_missing_accessibility_macos()


@given("a fixture with Settings plugins, permissions, marks, snippets, and quicklinks")
def step_fixture_settings_management(context) -> None:
    context.world.presets.seed_settings_management_data()


@given("a local WebDAV mock server with user {string} and password {string}")
def step_fixture_webdav_server(context, username: str, password: str) -> None:
    context.world.presets.mark_onboarding_done()
    context.world.start_webdav_server("/dav", username=username, password=password)


@when("I launch Spark")
def step_launch_spark(context) -> None:
    context.world.ensure_app_running()


@then("the launcher shows text {string}")
def step_launcher_shows_text(context, text: str) -> None:
    context.world.launcher.require_text(text)


@then("the launcher hides text {string}")
def step_launcher_hides_text(context, text: str) -> None:
    context.world.launcher.require_absent(text)


@then("the launcher shows node {string}")
def step_launcher_shows_node(context, test_id: str) -> None:
    context.world.launcher.wait_for_node(test_id)


@then("the launcher hides node {string}")
def step_launcher_hides_node(context, test_id: str) -> None:
    context.world.launcher.wait_until_gone(test_id)
