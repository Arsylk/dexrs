.class public Lbl/SubG;
.super Lbl/SupG;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Lbl/SupG;-><init>()V
    return-void
.end method

.method public pick(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 3
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "<U:",
            "Ljava/lang/Object;",
            ">(TU;)TU;"
        }
    .end annotation
    const/4 v0, 0x0
    return-object v0
.end method

# A staticized invoke-super of a method whose result is typed by its own type variable.
.method public static callPick(Lbl/SubG;)Ljava/lang/String;
    .registers 2
    const-string v0, "x"
    invoke-super {p0, v0}, Lbl/SupG;->pick(Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v0
    check-cast v0, Ljava/lang/String;
    return-object v0
.end method
