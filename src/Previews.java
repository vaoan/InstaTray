import java.awt.Component;
import java.awt.Container;
import java.awt.Graphics2D;
import java.awt.image.BufferedImage;
import java.io.File;
import java.io.IOException;
import javax.imageio.ImageIO;

/** The windows' --preview mode: pictures of them without showing them. */
final class Previews {
    private Previews() {
    }

    /** Lays the content out and saves it as a PNG at twice its size (as a Retina screen shows it). */
    static void png(Container content, File out) throws IOException {
        layoutAll(content);
        BufferedImage img = new BufferedImage(content.getWidth() * 2, content.getHeight() * 2, BufferedImage.TYPE_INT_ARGB);
        Graphics2D g = img.createGraphics();
        g.scale(2, 2);
        content.printAll(g);
        g.dispose();
        ImageIO.write(img, "png", out);
    }

    static void layoutAll(Component c) {
        c.doLayout();
        if (c instanceof Container k) for (Component x : k.getComponents()) layoutAll(x);
    }
}
