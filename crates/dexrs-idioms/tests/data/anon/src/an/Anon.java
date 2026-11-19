package an;

import java.io.ByteArrayOutputStream;
import java.util.ArrayList;
import java.util.List;

/**
 * The anonymous classes tests/anon.rs decompiles, recompiles and runs: one method per lifted
 * refusal of the anonymous-classes pass (readability run R1). main prints what each computes.
 */
public class Anon {
    String name = "anon";
    int count;
    final List<String> log = new ArrayList<>();

    /** L4: an anonymous instance held in a variable and used through it, then passed on. */
    String held() {
        Runnable r = new Runnable() {
            public void run() {
                log.add("run " + name);
            }
        };
        r.run();
        List<Runnable> rs = new ArrayList<>();
        rs.add(r);
        rs.get(0).run();
        ByteArrayOutputStream out = new ByteArrayOutputStream(8) {
            @Override
            public synchronized String toString() {
                return "buf:" + size();
            }
        };
        out.write(65);
        out.write(66);
        return out.toString() + " " + out.size() + " " + log;
    }

    /** L5: a member the anonymous class declares, reached through its creation. */
    int direct() {
        return new Object() {
            int twice(int x) {
                return 2 * x + count;
            }
        }.twice(21);
    }

    /**
     * L1: nested anonymous classes; the inner one reads the outer instance through the outer
     * anonymous class's enclosing instance (this$0.this$0) and a local of its method.
     */
    String nested(final String prefix) {
        final StringBuilder sb = new StringBuilder();
        Runnable outer = new Runnable() {
            public void run() {
                final String in = prefix + count;
                Thread t = new Thread() {
                    public void run() {
                        sb.append(in).append(':').append(name).append(';');
                        count++;
                    }
                };
                t.run();
            }
        };
        outer.run();
        outer.run();
        return sb.toString();
    }

    /**
     * L1: a member inner class whose constructor creates an anonymous class reading both
     * enclosing instances (Anon.this through this$1.this$0).
     */
    class Popup {
        final Runnable action;
        int clicks;

        Popup(String label) {
            action = new Runnable() {
                public void run() {
                    clicks++;
                    log.add(label + clicks + name + count);
                }
            };
        }
    }

    String popup() {
        Popup p = new Popup("p");
        p.action.run();
        p.action.run();
        return p.clicks + " " + log;
    }

    /** A value source that may throw. */
    interface Source<T> {
        T get() throws Exception;
    }

    /** L2: the captured value is held in a variable d8 assigns on two paths. */
    <T> String copied(Source<T> src) {
        T t;
        try {
            t = src.get();
        } catch (Exception e) {
            t = null;
        }
        final T result = t;
        Runnable r = new Runnable() {
            public void run() {
                log.add("got " + result);
            }
        };
        r.run();
        return String.valueOf(log);
    }

    /** A click handler. */
    interface Click {
        String click();
    }

    /** L6: an instance field initialiser of the anonymous body reading the enclosing instance. */
    Click click() {
        return new Click() {
            final String label = name.toUpperCase() + count;
            int times;

            public String click() {
                times++;
                return label + "!" + times;
            }
        };
    }

    /** A value getter. */
    interface Get {
        String get();
    }

    Runnable pick(Runnable r) {
        return r;
    }

    /**
     * L6 with anonymous classes in the moved values: the outer anonymous body's field
     * initialisers hold the inner anonymous classes, created directly and as an argument.
     */
    Get nest3() {
        return new Get() {
            final Runnable inner = new Runnable() {
                public void run() {
                    log.add("inner3");
                }
            };
            final Runnable picked = pick(new Runnable() {
                public void run() {
                    log.add("picked3");
                }
            });
            final String n = name;

            public String get() {
                inner.run();
                picked.run();
                return "ok3" + n;
            }
        };
    }

    /** A superclass taking a task. */
    static class Base {
        final Runnable task;

        Base(Runnable task) {
            this.task = task;
        }
    }

    /**
     * L3: an anonymous class created in the superclass constructor's arguments of an inner
     * class, where no instance of In exists yet: javac captures Anon.this, the enclosing
     * instance of In, as a variable of the anonymous class.
     */
    class In extends Base {
        In() {
            super(new Runnable() {
                public void run() {
                    count++;
                    log.add("in" + count);
                }
            });
        }
    }

    String inSuper() {
        In i = new In();
        i.task.run();
        i.task.run();
        return count + " " + log;
    }

    public static void main(String[] args) {
        Anon a = new Anon();
        System.out.println("held " + a.held());
        System.out.println("direct " + a.direct());
        System.out.println("nested " + a.nested("x"));
        a.log.clear();
        System.out.println("popup " + a.popup());
        a.log.clear();
        System.out.println("copied " + a.copied(() -> "v") + " " + a.copied(() -> {
            throw new Exception("no");
        }));
        Click c = a.click();
        a.count = 100;
        System.out.println("click " + c.click() + " " + c.click() + " " + a.click().click());
        a.log.clear();
        System.out.println("nest3 " + a.nest3().get() + " " + a.log);
        a.log.clear();
        System.out.println("inSuper " + a.inSuper());
    }
}
