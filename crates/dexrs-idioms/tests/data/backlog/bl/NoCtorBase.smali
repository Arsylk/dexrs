.class public abstract Lbl/NoCtorBase;
.super Lbl/NB;

# No constructor (R8 removed it), and a subclass without one either: javac's default
# constructor of NoCtorSub calls the one synthesised here, which is protected.

.method public static name()Ljava/lang/String;
    .registers 1
    const-string v0, "base"
    return-object v0
.end method
