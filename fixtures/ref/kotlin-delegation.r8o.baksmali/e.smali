.class public final Le;
.super Ln0;
.source "r8-map-id-0c249c5cb9f8ab57c4a7d70220ea087446005bd4f68c230235eff18a078d4a9e"


# virtual methods
.method public final c(Lg0;Ljava/lang/Integer;Ljava/lang/Integer;)Z
    .registers 4

    .line 1
    invoke-virtual {p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 2
    .line 3
    .line 4
    invoke-virtual {p3}, Ljava/lang/Number;->intValue()I

    .line 5
    .line 6
    .line 7
    move-result p0

    .line 8
    if-ltz p0, :cond_0

    .line 9
    .line 10
    const/4 p0, 0x1

    .line 11
    return p0

    .line 12
    :cond_0
    const/4 p0, 0x0

    .line 13
    return p0
.end method
