import dev.llir.template.ScreenState;
import java.util.Map;

public final class ScreenStateTest {
    private static void check(boolean condition) {
        if (!condition) throw new AssertionError();
    }

    public static void main(String[] args) {
        ScreenState state = new ScreenState();
        check(state.takeUpdates().size() == 3);
        check(state.takeUpdates().isEmpty());
        state.setStatus("ready");
        Map<String, String> changed = state.takeUpdates();
        check(changed.size() == 1 && "ready".equals(changed.get("status")));
        state.navigate(ScreenState.DETAILS);
        changed = state.takeUpdates();
        check(changed.size() == 2 && "Back".equals(changed.get("navigation")));
        ScreenState restored = new ScreenState();
        restored.restore(state.screen(), state.status());
        check("details".equals(restored.screen()) && "ready".equals(restored.status()));
        check(restored.takeUpdates().size() == 3);
        try {
            restored.navigate("unknown");
            throw new AssertionError();
        } catch (IllegalArgumentException expected) {
            check("details".equals(restored.screen()));
        }
    }
}
