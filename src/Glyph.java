import java.awt.BasicStroke;
import java.awt.Color;
import java.awt.Graphics2D;
import java.awt.geom.*;

/** 12×12 vector icons for the buttons (emoji render unreliably in Swing). */
enum Glyph {
    CROSS, UP, PLAY, MAGNIFIER, GLOBE, RETRY, TRASH, GEAR, MORE;

    static Glyph of(JobView.Action a) {
        return switch (a) {
            case CANCEL, REMOVE -> CROSS;
            case TOP -> UP;
            case PLAY -> PLAY;
            case REVEAL -> MAGNIFIER;
            case OPEN_PAGE -> GLOBE;
            case RETRY -> RETRY;
            case DELETE, DELETE_FILE -> TRASH;
            case ACTIONS -> MORE;
        };
    }

    void paint(Graphics2D g0, double x, double y, Color c) {
        Graphics2D g = (Graphics2D) g0.create();
        g.translate(x, y);
        g.setColor(c);
        g.setStroke(new BasicStroke(1.5f, BasicStroke.CAP_ROUND, BasicStroke.JOIN_ROUND));
        switch (this) {
            case CROSS -> {
                g.draw(new Line2D.Double(2.5, 2.5, 9.5, 9.5));
                g.draw(new Line2D.Double(9.5, 2.5, 2.5, 9.5));
            }
            case UP -> {
                g.draw(new Line2D.Double(1.5, 1.5, 10.5, 1.5));
                g.draw(new Line2D.Double(6, 4, 6, 11));
                g.draw(new Line2D.Double(3, 7, 6, 4));
                g.draw(new Line2D.Double(9, 7, 6, 4));
            }
            case PLAY -> {
                Path2D t = new Path2D.Double();
                t.moveTo(3, 1.5);
                t.lineTo(10.5, 6);
                t.lineTo(3, 10.5);
                t.closePath();
                g.fill(t);
            }
            case MAGNIFIER -> {
                g.draw(new Ellipse2D.Double(1.5, 1.5, 7, 7));
                g.draw(new Line2D.Double(7.5, 7.5, 10.5, 10.5));
            }
            case GLOBE -> {
                g.setStroke(new BasicStroke(1.2f));
                g.draw(new Ellipse2D.Double(1, 1, 10, 10));
                g.draw(new Ellipse2D.Double(3.8, 1, 4.4, 10));
                g.draw(new Line2D.Double(1, 6, 11, 6));
            }
            case RETRY -> {
                g.draw(new Arc2D.Double(1.5, 1.5, 9, 9, 60, 280, Arc2D.OPEN));
                Path2D head = new Path2D.Double();
                head.moveTo(8.2, 0.4);
                head.lineTo(9.6, 3.4);
                head.lineTo(6.4, 3.8);
                g.draw(head);
            }
            case MORE -> { // ⋯
                for (double cx : new double[]{2, 6, 10}) g.fill(new Ellipse2D.Double(cx - 1.4, 4.6, 2.8, 2.8));
            }
            case TRASH -> {
                g.draw(new Line2D.Double(1.5, 3, 10.5, 3));
                g.draw(new Line2D.Double(4.5, 3, 4.5, 1.5));
                g.draw(new Line2D.Double(4.5, 1.5, 7.5, 1.5));
                g.draw(new Line2D.Double(7.5, 1.5, 7.5, 3));
                Path2D can = new Path2D.Double();
                can.moveTo(2.8, 3);
                can.lineTo(3.5, 11);
                can.lineTo(8.5, 11);
                can.lineTo(9.2, 3);
                g.draw(can);
            }
            case GEAR -> {
                Path2D gear = new Path2D.Double(Path2D.WIND_EVEN_ODD);
                for (int i = 0; i < 16; i++) { // 8 teeth: alternate outer and inner radius
                    double a = Math.PI / 8 * i - Math.PI / 16, r = i % 2 == 0 ? 6 : 4.6;
                    double x1 = 6 + Math.cos(a) * r, y1 = 6 + Math.sin(a) * r;
                    double a2 = a + Math.PI / 8, x2 = 6 + Math.cos(a2) * r, y2 = 6 + Math.sin(a2) * r;
                    if (i == 0) gear.moveTo(x1, y1);
                    else gear.lineTo(x1, y1);
                    gear.lineTo(x2, y2);
                }
                gear.closePath();
                gear.append(new Ellipse2D.Double(4, 4, 4, 4), false);
                g.fill(gear);
            }
        }
        g.dispose();
    }
}
