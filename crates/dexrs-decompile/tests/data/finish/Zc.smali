# See Zb.smali: kotlinc's bridge to the inherited compare(String, String).
.class public final Lt/Zc;
.super Lt/Zb;
.source "SourceFile"

.implements Ljava/util/Comparator;

.annotation system Ldalvik/annotation/Signature;
    value = {
        "Lt/Zb;",
        "Ljava/util/Comparator<",
        "Ljava/lang/String;",
        ">;"
    }
.end annotation

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Lt/Zb;-><init>()V
    return-void
.end method

.method public bridge synthetic compare(Ljava/lang/Object;Ljava/lang/Object;)I
    .registers 4
    check-cast p1, Ljava/lang/String;
    check-cast p2, Ljava/lang/String;
    invoke-virtual {p0, p1, p2}, Lt/Zc;->compare(Ljava/lang/String;Ljava/lang/String;)I
    move-result v0
    return v0
.end method
