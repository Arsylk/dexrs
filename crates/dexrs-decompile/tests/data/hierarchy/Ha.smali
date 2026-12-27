# The sources of hierarchy.dex, assembled as finish.dex is (finish/Cst.smali).
# R8 dropped the Signature of Ha<T> and kept those of its subclasses.
.class public abstract Lt/Ha;
.super Ljava/lang/Object;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public abstract put(Ljava/lang/Object;)Ljava/lang/String;
.end method
