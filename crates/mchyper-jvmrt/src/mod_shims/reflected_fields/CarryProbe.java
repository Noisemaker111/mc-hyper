import tschipp.carryon.config.PropertyData;

public class CarryProbe {
    public boolean active;
    public int count = 8;
    public double size;

    public static int probe() throws Exception {
        CarryProbe config = new CarryProbe();
        PropertyData flag = new PropertyData(config, CarryProbe.class.getField("active"), null);
        PropertyData number = new PropertyData(config, CarryProbe.class.getField("count"), null);
        PropertyData scale = new PropertyData(config, CarryProbe.class.getField("size"), null);
        flag.setBoolean(true);
        number.setInt(37);
        scale.setDouble(4.25);
        if (!config.active || config.count != 37 || config.size != 4.25) return -1;
        // This caller catches the conversion failure, so inspect storage too.
        number.setDouble(19.0);
        if (config.count != 37 || !flag.getBoolean() || scale.getDouble() != 4.25) return -2;
        return number.getInt();
    }

    public static void main(String[] args) throws Exception {
        System.out.println(probe());
    }
}
