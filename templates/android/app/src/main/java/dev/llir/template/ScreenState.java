package dev.llir.template;

import java.util.LinkedHashMap;
import java.util.Map;

/** UI-thread-owned screen state. Node IDs remain stable across renders. */
public final class ScreenState {
    public static final String HOME = "home";
    public static final String DETAILS = "details";
    private String screen = HOME;
    private String status = "";
    private boolean dirty = true;
    private final Map<String, String> rendered = new LinkedHashMap<>();

    public String screen() { return screen; }
    public String status() { return status; }

    public void navigate(String destination) {
        if (!HOME.equals(destination) && !DETAILS.equals(destination))
            throw new IllegalArgumentException("Unknown screen");
        if (!screen.equals(destination)) {
            screen = destination;
            dirty = true;
        }
    }

    public void setStatus(String value) {
        if (value == null) throw new IllegalArgumentException("Null status");
        if (!status.equals(value)) {
            status = value;
            dirty = true;
        }
    }

    public void restore(String savedScreen, String savedStatus) {
        navigate(savedScreen == null ? HOME : savedScreen);
        setStatus(savedStatus == null ? "" : savedStatus);
        dirty = true;
    }

    /** Consume a render request. An unchanged state produces no view updates. */
    public Map<String, String> takeUpdates() {
        Map<String, String> updates = new LinkedHashMap<>();
        if (!dirty) return updates;
        addChanged(updates, "title", DETAILS.equals(screen) ? "Details" : "LLIR Template");
        addChanged(updates, "status", status);
        addChanged(updates, "navigation", DETAILS.equals(screen) ? "Back" : "Details");
        dirty = false;
        return updates;
    }

    private void addChanged(Map<String, String> updates, String key, String value) {
        if (!value.equals(rendered.get(key))) {
            updates.put(key, value);
            rendered.put(key, value);
        }
    }
}
