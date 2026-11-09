.class public final Lr8/EB;
.super Ljava/lang/Object;

# Not enumEntries: sorts the array it is given before keeping it.

.method public static final a([Ljava/lang/Enum;)Lr8/EL;
    .registers 2
    invoke-static {p0}, Ljava/util/Arrays;->sort([Ljava/lang/Object;)V
    new-instance v0, Lr8/EL;
    invoke-direct {v0, p0}, Lr8/EL;-><init>([Ljava/lang/Enum;)V
    return-object v0
.end method
