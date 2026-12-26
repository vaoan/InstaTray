import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

public class JsonTest {
    public static void main(String[] args) {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("s", "tab\there \"q\" back\\slash\nnew line ñ ✔ \u0001");
        m.put("n", 42L);
        m.put("neg", -7L);
        m.put("d", 1.5);
        m.put("t", true);
        m.put("nil", null);
        m.put("list", List.of("a", 1L, false));
        m.put("obj", Map.of("k", "v"));
        String line = Json.write(m);
        T.check("oneLine", !line.contains("\n") && !line.contains("\r"), line);
        T.eq("roundTrip", m, Json.parse(line));
        T.eq("integralIsLong", Long.class, Json.parse("12").getClass());
        T.eq("unicodeEscape", "é", Json.parse("\"\\u00e9\""));
        T.eq("spaces", Map.of("a", List.of()), Json.parse(" { \"a\" : [ ] } "));
        for (String bad : new String[]{"", "{", "{\"a\":}", "[1,]", "\"open", "tru", "{} x", "{a:1}"}) {
            boolean threw = false;
            try {
                Json.parse(bad);
            } catch (IllegalArgumentException e) {
                threw = true;
            }
            T.check("rejects " + bad, threw, bad);
        }
        T.done();
    }
}
