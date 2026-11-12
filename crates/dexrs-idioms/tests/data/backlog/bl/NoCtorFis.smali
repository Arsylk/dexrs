.class public Lbl/NoCtorFis;
.super Ljava/io/FileInputStream;

# No constructor (R8 removed them): a framework superclass whose constructors all take a
# parameter, the one the stub rule chooses declaring a checked exception.

.method public static isStream(Ljava/lang/Object;)Z
    .registers 2
    instance-of v0, p0, Ljava/io/FileInputStream;
    return v0
.end method
