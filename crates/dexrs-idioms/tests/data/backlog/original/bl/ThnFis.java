package bl;

public class ThnFis extends java.io.FileInputStream {
    public java.io.FileDescriptor fd;

    public ThnFis(String s) throws java.io.FileNotFoundException {
        super(s);
    }

    private ThnFis(int i) {
        super((java.io.FileDescriptor) Log.npe());
    }
}
