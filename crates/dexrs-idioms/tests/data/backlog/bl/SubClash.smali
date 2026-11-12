.class public Lbl/SubClash;
.super Lbl/SupA;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Lbl/SupA;-><init>()V
    return-void
.end method

# A method named as the helper would be: the helper takes the next name.
.method public dexrs$super$greet(I)Ljava/lang/String;
    .registers 3
    const-string v0, "declared"
    return-object v0
.end method

.method public static callGreet(Lbl/SubClash;I)Ljava/lang/String;
    .registers 3
    invoke-super {p0, p1}, Lbl/SupA;->greet(I)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
