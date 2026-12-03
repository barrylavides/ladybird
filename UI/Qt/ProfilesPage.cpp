/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <AK/JsonArray.h>
#include <AK/JsonObject.h>
#include <AK/JsonValue.h>
#include <AK/LexicalPath.h>
#include <LibURL/InternalURLs.h>
#include <UI/Qt/Application.h>
#include <UI/Qt/ProfilesPage.h>
#include <UI/Qt/StringUtils.h>
#include "ProfilesFFI.h"

#include <QCoreApplication>
#include <QMenu>
#include <QPoint>
#include <QProcess>
#include <QStandardPaths>
#include <QWidget>

namespace Ladybird {

static ByteString resolve_profiles_parent_dir(ByteString const& current_dir, bool is_temporary, QStandardPaths::StandardLocation fallback_location)
{
    if (!is_temporary && !current_dir.is_empty())
        return LexicalPath::dirname(current_dir);

    auto base = ak_byte_string_from_qstring(QStandardPaths::writableLocation(fallback_location));
    return LexicalPath::join(base, "Ladybird"sv, "Profiles"sv).string();
}

ProfilesBridge::ProfilesBridge(ByteString const& config_directory, ByteString const& data_directory, ByteString const& current_profile_id, bool is_temporary)
    : m_current_profile_id(current_profile_id)
    , m_is_temporary(is_temporary)
{
    auto config_profiles_dir = resolve_profiles_parent_dir(config_directory, is_temporary, QStandardPaths::GenericConfigLocation);
    auto data_profiles_dir = resolve_profiles_parent_dir(data_directory, is_temporary, QStandardPaths::GenericDataLocation);
    m_handle = ProfilesFFI::profiles_create(
        config_profiles_dir.characters(),
        data_profiles_dir.characters(),
        m_current_profile_id.characters(),
        m_is_temporary);

    if (!m_is_temporary) {
        auto response_json = invoke_rust("loadProfiles"sv, "{}"sv);
        auto parsed = JsonValue::from_string(response_json);
        if (!parsed.is_error() && parsed.value().is_object()) {
            if (auto state = parsed.value().as_object().get_object("state"sv); state.has_value())
                update_cached_display_name_from_state(*state);
        }
    }
}

QString ProfilesBridge::window_title_profile_label() const
{
    if (m_is_temporary)
        return QStringLiteral("Guest");

    if (m_current_profile_id == "developer"sv
        && (m_current_display_name.isEmpty() || m_current_display_name == QStringLiteral("Developer"))) {
        return QStringLiteral("Default");
    }

    if (!m_current_display_name.isEmpty())
        return m_current_display_name;

    if (m_current_profile_id.is_empty() || m_current_profile_id == "default"sv || m_current_profile_id == "developer"sv)
        return QStringLiteral("Default");

    return qstring_from_ak_string(m_current_profile_id);
}

bool ProfilesBridge::update_cached_display_name_from_state(JsonObject const& state)
{
    if (m_is_temporary)
        return false;

    QString updated_name;
    if (auto profiles = state.get_array("profiles"sv); profiles.has_value()) {
        profiles->for_each([&](JsonValue const& value) {
            if (!value.is_object())
                return;
            auto const& obj = value.as_object();
            auto id = obj.get_string("id"sv);
            auto is_current = obj.get_bool("is_current"sv).value_or(false);
            if (!is_current && (!id.has_value() || id->bytes_as_string_view() != m_current_profile_id.view()))
                return;
            auto display_name = obj.get_string("display_name"sv);
            if (display_name.has_value() && !display_name->is_empty())
                updated_name = qstring_from_ak_string(*display_name);
            else if (id.has_value())
                updated_name = qstring_from_ak_string(*id);
        });
    }

    if (updated_name.isEmpty() || updated_name == m_current_display_name)
        return false;

    m_current_display_name = updated_name;
    return true;
}

ProfilesBridge::~ProfilesBridge()
{
    if (m_handle) {
        ProfilesFFI::profiles_destroy(m_handle);
        m_handle = nullptr;
    }
}

void ProfilesBridge::register_page(ProfilesPage& page)
{
    m_pages.append(&page);
}

void ProfilesBridge::unregister_page(ProfilesPage& page)
{
    m_pages.remove_all_matching([&](ProfilesPage* candidate) {
        return candidate == &page;
    });
}

void ProfilesBridge::open_profiles_page()
{
    Application::the().activate_or_open_tab_with_url(URL::about_profiles());
}

void ProfilesBridge::launch_profile(ByteString const& profile_id)
{
    if (profile_id.is_empty())
        return;

    auto executable = QCoreApplication::applicationFilePath();
    QProcess::startDetached(executable, { QStringLiteral("--profile"), qstring_from_ak_string(profile_id) });
}

void ProfilesBridge::launch_guest_profile()
{
    auto executable = QCoreApplication::applicationFilePath();
    QProcess::startDetached(executable, { QStringLiteral("--temporary-profile") });
}

ByteString ProfilesBridge::invoke_rust(StringView name, ByteString const& data_json)
{
    if (!m_handle)
        return {};
    ByteString name_bytes { name };
    auto* raw = ProfilesFFI::profiles_handle_message(m_handle, name_bytes.characters(), data_json.characters());
    ByteString response = raw ? ByteString { raw } : ByteString {};
    ProfilesFFI::profiles_free_string(raw);
    return response;
}

void ProfilesBridge::show_switcher_menu(QWidget& anchor)
{
    auto response_json = invoke_rust("loadProfiles"sv, "{}"sv);
    auto parsed = JsonValue::from_string(response_json);

    QMenu menu(&anchor);
    QString current_label = m_is_temporary ? QStringLiteral("Guest (temporary)") : qstring_from_ak_string(m_current_profile_id);

    Vector<QPair<String, QString>> other_profiles;
    if (!parsed.is_error() && parsed.value().is_object()) {
        if (auto state = parsed.value().as_object().get_object("state"sv); state.has_value()) {
            if (update_cached_display_name_from_state(*state))
                Application::the().update_window_titles();
            if (auto profiles = state->get_array("profiles"sv); profiles.has_value()) {
                profiles->for_each([&](JsonValue const& value) {
                    if (!value.is_object())
                        return;
                    auto const& obj = value.as_object();
                    auto id = obj.get_string("id"sv);
                    auto display_name = obj.get_string("display_name"sv);
                    auto is_current = obj.get_bool("is_current"sv).value_or(false);
                    if (!id.has_value())
                        return;
                    auto label = qstring_from_ak_string(display_name.value_or(*id));
                    if (is_current)
                        current_label = label;
                    else
                        other_profiles.append({ *id, label });
                });
            }
        }
    }

    auto* header = menu.addAction(QStringLiteral("Profile: %1").arg(current_label));
    header->setEnabled(false);

    if (!other_profiles.is_empty()) {
        menu.addSeparator();
        for (auto const& [id, label] : other_profiles) {
            auto* action = menu.addAction(QStringLiteral("Switch to %1").arg(label));
            String profile_id = id;
            QObject::connect(action, &QAction::triggered, &menu, [this, profile_id] {
                JsonObject payload;
                payload.set("id"sv, profile_id);
                auto resp = invoke_rust("launchProfile"sv, payload.serialized().to_byte_string());
                dispatch_response(nullptr, resp);
            });
        }
    }

    menu.addSeparator();
    auto* guest_action = menu.addAction(QStringLiteral("Open Guest Window"));
    QObject::connect(guest_action, &QAction::triggered, &menu, [this] {
        launch_guest_profile();
    });

    auto* manage_action = menu.addAction(QStringLiteral("Manage Profiles…"));
    QObject::connect(manage_action, &QAction::triggered, &menu, [this] {
        open_profiles_page();
    });

    menu.exec(anchor.mapToGlobal(QPoint(0, anchor.height())));
}

void ProfilesBridge::handle_webui_message(ProfilesPage& sender, String const& name, JsonValue const& data)
{
    auto response_json = invoke_rust(name, data.serialized().to_byte_string());
    dispatch_response(&sender, response_json);
}

void ProfilesBridge::dispatch_response(ProfilesPage* sender, ByteString const& response_json)
{
    auto parsed = JsonValue::from_string(response_json);
    if (parsed.is_error() || !parsed.value().is_object())
        return;

    auto const& object = parsed.value().as_object();

    if (auto launch_id = object.get_string("launch_profile"sv); launch_id.has_value() && !launch_id->is_empty())
        launch_profile(launch_id->to_byte_string());

    if (object.get_bool("launch_temporary"sv).value_or(false))
        launch_guest_profile();

    if (sender) {
        if (auto error = object.get_string("error"sv); error.has_value() && !error->is_empty())
            sender->send_to_page("profilesError"_string, JsonValue { *error });
    }

    if (auto state = object.get("state"sv); state.has_value()) {
        if (state->is_object() && update_cached_display_name_from_state(state->as_object()))
            Application::the().update_window_titles();
        for (auto* page : m_pages)
            page->send_to_page("profilesUpdated"_string, *state);
    }
}

ProfilesPage::ProfilesPage(u64 web_ui_id, ProfilesBridge& bridge)
    : WebUIPage(web_ui_id)
    , m_bridge(bridge)
{
    m_bridge.register_page(*this);
}

ProfilesPage::~ProfilesPage()
{
    m_bridge.unregister_page(*this);
}

void ProfilesPage::received_message(String const& name, JsonValue const& data)
{
    m_bridge.handle_webui_message(*this, name, data);
}

}
