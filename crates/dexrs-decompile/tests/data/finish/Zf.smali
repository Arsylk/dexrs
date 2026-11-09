# See Zb.smali: the bridge to the final compare(String, String) Ze declares.
.class public final Lt/Zf;
.super Lt/Ze;
.source "SourceFile"

.implements Ljava/util/Comparator;

.annotation system Ldalvik/annotation/Signature;
    value = {
        "Lt/Ze;",
        "Ljava/util/Comparator<",
        "Ljava/lang/String;",
        ">;"
    }
.end annotation

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Lt/Ze;-><init>()V
    return-void
.end method

.method public bridge synthetic compare(Ljava/lang/Object;Ljava/lang/Object;)I
    .registers 4
    check-cast p1, Ljava/lang/String;
    check-cast p2, Ljava/lang/String;
    invoke-virtual {p0, p1, p2}, Lt/Zf;->compare(Ljava/lang/String;Ljava/lang/String;)I
    move-result v0
    return v0
.end method
