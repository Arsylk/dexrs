# The sources of names.dex, assembled with smali 3.0.10:
#   java -cp "<jadx>/lib/*" com.android.tools.smali.smali.Main a -o ../names.dex *.smali
# (Cap, Cap$1, CapL: a class with a capture whose static method a lambda class calls, so it
# has no place in the method creating it. One, One$1: a lambda class
# without captures and its INSTANCE. Sup, Sup$1: a class created in the arguments of a
# constructor call. Hid, Hid$P, Hid$F, HidUse, HidFar: private member
# classes other units name. Ext: names Java cannot write. Fd, Fd$a, FdL, FdUse: a field named
# like a member class a method reference names. Col, Col$1, ColUse: an enum constant's body
# class as a type, and `$VALUES` read by another unit. Amb: synthetic constructors a `null`
# cannot tell apart. Prot, Low: a protected field its subclass's own field hides.
# St0, St: the same for a static field.)
.class public Ln/Cap;
.super Ljava/lang/Object;

.method public static make(Ljava/lang/String;)Ljava/lang/Object;
    .registers 2
    new-instance v0, Ln/Cap$1;
    invoke-direct {v0, p0}, Ln/Cap$1;-><init>(Ljava/lang/String;)V
    return-object v0
.end method
