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

namespace Ladybird::TabSaverFFI {
struct TabSaverHandle;
}

namespace Ladybird {

class SavedTabsPage;

class TabSaverBridge final {
    AK_MAKE_NONCOPYABLE(TabSaverBridge);
    AK_MAKE_NONMOVABLE(TabSaverBridge);

public:
    AK_ALLOC_WITH_KMALLOC;

    explicit TabSaverBridge(ByteString const& data_directory);
    ~TabSaverBridge();

    void collapse_active_window_tabs();
    void open_saved_tabs_page();
    void handle_webui_message(SavedTabsPage& sender, String const& name, JsonValue const& data);

    void register_page(SavedTabsPage& page);
    void unregister_page(SavedTabsPage& page);

private:
    void dispatch_response(SavedTabsPage* sender, ByteString const& response_json);

    TabSaverFFI::TabSaverHandle* m_handle { nullptr };
    Vector<SavedTabsPage*> m_pages;
};

class SavedTabsPage final : public WebUIPage {
public:
    SavedTabsPage(u64 web_ui_id, TabSaverBridge& bridge);
    virtual ~SavedTabsPage() override;

    virtual void received_message(String const& name, JsonValue const& data) override;
    void send_to_page(String name, JsonValue data) const { send_message(move(name), move(data)); }

private:
    TabSaverBridge& m_bridge;
};

}
