.class public final Lfx/java/records34/Records34;
.super Ljava/lang/Object;
.source "Records34.java"


# annotations
.annotation system Ldalvik/annotation/MemberClasses;
    value = {
        Lfx/java/records34/Records34$Interval;,
        Lfx/java/records34/Records34$Span;,
        Lfx/java/records34/Records34$Entry;,
        Lfx/java/records34/Records34$Label;
    }
.end annotation


# direct methods
.method private constructor <init>()V
    .registers 1

    .line 14
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method public static entryEquals(Ljava/lang/String;D)Z
    .registers 6
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "key",
            "weight"
        }
    .end annotation

    .line 91
    new-instance v0, Lfx/java/records34/Records34$Entry;

    const-string v1, "v"

    invoke-direct {v0, p0, v1, p1, p2}, Lfx/java/records34/Records34$Entry;-><init>(Ljava/lang/Comparable;Ljava/lang/Object;D)V

    new-instance v2, Lfx/java/records34/Records34$Entry;

    invoke-direct {v2, p0, v1, p1, p2}, Lfx/java/records34/Records34$Entry;-><init>(Ljava/lang/Comparable;Ljava/lang/Object;D)V

    invoke-virtual {v0, v2}, Lfx/java/records34/Records34$Entry;->equals(Ljava/lang/Object;)Z

    move-result p0

    return p0
.end method

.method public static entryOrder(Ljava/lang/String;Ljava/lang/String;)Z
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "a",
            "b"
        }
    .end annotation

    const/4 v0, 0x1

    .line 87
    invoke-static {v0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v0

    invoke-static {p0, v0}, Lfx/java/records34/Records34$Entry;->of(Ljava/lang/Comparable;Ljava/lang/Object;)Lfx/java/records34/Records34$Entry;

    move-result-object p0

    const/4 v0, 0x2

    invoke-static {v0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v0

    invoke-static {p1, v0}, Lfx/java/records34/Records34$Entry;->of(Ljava/lang/Comparable;Ljava/lang/Object;)Lfx/java/records34/Records34$Entry;

    move-result-object p1

    invoke-virtual {p0, p1}, Lfx/java/records34/Records34$Entry;->before(Lfx/java/records34/Records34$Entry;)Z

    move-result p0

    return p0
.end method

.method public static entryText(Ljava/lang/String;I)Ljava/lang/String;
    .registers 2
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "key",
            "value"
        }
    .end annotation

    .line 83
    invoke-static {p1}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object p1

    invoke-static {p0, p1}, Lfx/java/records34/Records34$Entry;->of(Ljava/lang/Comparable;Ljava/lang/Object;)Lfx/java/records34/Records34$Entry;

    move-result-object p0

    invoke-virtual {p0}, Lfx/java/records34/Records34$Entry;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method

.method public static intervalEquals(IIII)Z
    .registers 5
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0,
            0x0
        }
        names = {
            "a",
            "b",
            "c",
            "d"
        }
    .end annotation

    .line 77
    new-instance v0, Lfx/java/records34/Records34$Interval;

    invoke-direct {v0, p0, p1}, Lfx/java/records34/Records34$Interval;-><init>(II)V

    .line 78
    new-instance p0, Lfx/java/records34/Records34$Interval;

    invoke-direct {p0, p2, p3}, Lfx/java/records34/Records34$Interval;-><init>(II)V

    .line 79
    invoke-virtual {v0, p0}, Lfx/java/records34/Records34$Interval;->equals(Ljava/lang/Object;)Z

    move-result p1

    if-eqz p1, :cond_0

    invoke-virtual {v0}, Lfx/java/records34/Records34$Interval;->hashCode()I

    move-result p1

    invoke-virtual {p0}, Lfx/java/records34/Records34$Interval;->hashCode()I

    move-result p0

    if-ne p1, p0, :cond_0

    const/4 p0, 0x1

    return p0

    :cond_0
    const/4 p0, 0x0

    return p0
.end method

.method public static intervalLength(II)I
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "start",
            "end"
        }
    .end annotation

    .line 68
    new-instance v0, Lfx/java/records34/Records34$Interval;

    invoke-direct {v0, p0, p1}, Lfx/java/records34/Records34$Interval;-><init>(II)V

    .line 69
    invoke-interface {v0}, Lfx/java/records34/Records34$Span;->isEmpty()Z

    move-result p0

    if-eqz p0, :cond_0

    const/4 p0, -0x1

    return p0

    :cond_0
    invoke-interface {v0}, Lfx/java/records34/Records34$Span;->length()I

    move-result p0

    return p0
.end method

.method public static intervalText(III)Ljava/lang/String;
    .registers 4
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0
        }
        names = {
            "start",
            "end",
            "by"
        }
    .end annotation

    .line 73
    new-instance v0, Lfx/java/records34/Records34$Interval;

    invoke-direct {v0, p0, p1}, Lfx/java/records34/Records34$Interval;-><init>(II)V

    invoke-virtual {v0, p2}, Lfx/java/records34/Records34$Interval;->shift(I)Lfx/java/records34/Records34$Interval;

    move-result-object p0

    invoke-virtual {p0}, Lfx/java/records34/Records34$Interval;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method
