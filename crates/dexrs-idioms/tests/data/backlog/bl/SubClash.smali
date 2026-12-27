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

# R8 inlined a method of the class into another: super on another instance, in an instance
# method.
.method public greetOther(Lbl/SubClash;I)Ljava/lang/String;
    .registers 4
    invoke-super {p1, p2}, Lbl/SupA;->greet(I)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
