.class public Lbl/PeekAfter;
.super Ljava/lang/Object;

# No Java original: IfcAfter's order (a call after the interface's last store) has no Java
# form (a class would add a constructor, an interface runs nothing after its last
# initialiser), so neither class is a subject of the comparison; the test asserts the
# fallback on the text.
.method public static peekAfter()V
    .registers 2
    sget-object v0, Ljava/lang/System;->out:Ljava/io/PrintStream;
    sget-object v1, Lbl/IfcAfter;->A:Ljava/lang/String;
    invoke-virtual {v0, v1}, Ljava/io/PrintStream;->println(Ljava/lang/String;)V
    return-void
.end method
