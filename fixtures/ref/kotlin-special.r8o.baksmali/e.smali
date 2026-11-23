.class public final synthetic Le;
.super Ljava/lang/Object;
.source "r8-map-id-40c95b71497aebd5f809a840ca452a0fc7774895a3c4c4948580a67e687786b4"

# interfaces
.implements La;


# virtual methods
.method public final a(Ljava/lang/Integer;)V
    .registers 3

    .line 1
    invoke-virtual {p1}, Ljava/lang/Integer;->intValue()I

    .line 2
    .line 3
    .line 4
    move-result p0

    .line 5
    new-instance p1, Ljava/lang/StringBuilder;

    .line 6
    .line 7
    const-string v0, "cb"

    .line 8
    .line 9
    invoke-direct {p1, v0}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 10
    .line 11
    .line 12
    invoke-virtual {p1, p0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 13
    .line 14
    .line 15
    invoke-virtual {p1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 16
    .line 17
    .line 18
    move-result-object p0

    .line 19
    invoke-static {p0}, Lfx/kotlin/special/SpecialKt;->log(Ljava/lang/String;)V

    .line 20
    .line 21
    .line 22
    return-void
.end method
