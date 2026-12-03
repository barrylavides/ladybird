/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#pragma once

#include <AK/ByteString.h>
#include <AK/Vector.h>
#include <AK/kmalloc.h>
#include <UI/Qt/WebUIPage.h>

#include <QString>

class QMenu;
class QWidget;

namespace Ladybird::ProfilesFFI {
struct ProfilesHandle;
}

namespace Ladybird {

class ProfilesPage;

class ProfilesBridge final {
    AK_MAKE_NONCOPYABLE(ProfilesBridge);
    AK_MAKE_NONMOVABLE(ProfilesBridge);

public:
    AK_ALLOC_WITH_KMALLOC;

    ProfilesBridge(ByteString const& config_directory, ByteString const& data_directory, ByteString const& current_profile_id, bool is_temporary);
    ~ProfilesBridge();

    void open_profiles_page();
    void show_switcher_menu(QWidget& anchor);
    void launch_profile(ByteString const& profile_id);
    void launch_guest_profile();
    void handle_webui_message(ProfilesPage& sender, String const& name, JsonValue const& data);

    ByteString const& current_profile_id() const { return m_current_profile_id; }
    bool is_temporary() const { return m_is_temporary; }
    QString window_title_profile_label() const;

    void register_page(ProfilesPage& page);
    void unregister_page(ProfilesPage& page);

private:
    ByteString invoke_rust(StringView name, ByteString const& data_json);
    void dispatch_response(ProfilesPage* sender, ByteString const& response_json);
    bool update_cached_display_name_from_state(JsonObject const& state);

    ProfilesFFI::ProfilesHandle* m_handle { nullptr };
    ByteString m_current_profile_id;
    QString m_current_display_name;
    bool m_is_temporary { false };
    Vector<ProfilesPage*> m_pages;
};

class ProfilesPage final : public WebUIPage {
public:
    ProfilesPage(u64 web_ui_id, ProfilesBridge& bridge);
    virtual ~ProfilesPage() override;

    virtual void received_message(String const& name, JsonValue const& data) override;
    void send_to_page(String name, JsonValue data) const { send_message(move(name), move(data)); }

private:
    ProfilesBridge& m_bridge;
};

}
