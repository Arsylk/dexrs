.class public final Lr8/GkUser;
.super Ljava/lang/Object;

# Creates Gk$A from another unit: `gk.new A(label)`.

.method public static make(Lr8/Gk;Ljava/lang/String;)Ljava/lang/Object;
    .registers 3
    new-instance v0, Lr8/Gk$A;
    invoke-direct {v0, p0, p1}, Lr8/Gk$A;-><init>(Lr8/Gk;Ljava/lang/String;)V
    return-object v0
.end method
