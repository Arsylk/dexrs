.class public final Lfx/java/records35/Records35;
.super Ljava/lang/Object;
.source "Records35.java"


# annotations
.annotation system Ldalvik/annotation/MemberClasses;
    value = {
        Lfx/java/records35/Records35$Range;,
        Lfx/java/records35/Records35$Tagged;,
        Lfx/java/records35/Records35$Unit;
    }
.end annotation


# direct methods
.method private constructor <init>()V
    .registers 1

    .line 12
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method public static describe(Ljava/lang/String;)Ljava/lang/String;
    .registers 1
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "tag"
        }
    .end annotation

    .line 48
    invoke-static {p0}, Lfx/java/records35/Records35$Tagged;->of(Ljava/lang/String;)Lfx/java/records35/Records35$Tagged;

    move-result-object p0

    invoke-virtual {p0}, Lfx/java/records35/Records35$Tagged;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method

.method public static hash(Ljava/lang/String;J)I
    .registers 5
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "tag",
            "stamp"
        }
    .end annotation

    .line 52
    new-instance v0, Lfx/java/records35/Records35$Tagged;

    invoke-direct {v0, p0, p1, p2}, Lfx/java/records35/Records35$Tagged;-><init>(Ljava/lang/String;J)V

    invoke-virtual {v0}, Lfx/java/records35/Records35$Tagged;->hashCode()I

    move-result v0

    new-instance v1, Lfx/java/records35/Records35$Tagged;

    invoke-direct {v1, p0, p1, p2}, Lfx/java/records35/Records35$Tagged;-><init>(Ljava/lang/String;J)V

    invoke-virtual {v1}, Lfx/java/records35/Records35$Tagged;->hashCode()I

    move-result p0

    if-ne v0, p0, :cond_0

    const/4 p0, 0x1

    return p0

    :cond_0
    const/4 p0, 0x0

    return p0
.end method

.method public static rangeLength(II)I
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

    .line 40
    new-instance v0, Lfx/java/records35/Records35$Range;

    invoke-direct {v0, p0, p1}, Lfx/java/records35/Records35$Range;-><init>(II)V

    invoke-virtual {v0}, Lfx/java/records35/Records35$Range;->length()I

    move-result p0

    return p0
.end method

.method public static rangesEqual(II)Z
    .registers 4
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

    .line 44
    new-instance v0, Lfx/java/records35/Records35$Range;

    invoke-direct {v0, p0, p1}, Lfx/java/records35/Records35$Range;-><init>(II)V

    new-instance v1, Lfx/java/records35/Records35$Range;

    invoke-direct {v1, p0, p1}, Lfx/java/records35/Records35$Range;-><init>(II)V

    invoke-virtual {v0, v1}, Lfx/java/records35/Records35$Range;->equals(Ljava/lang/Object;)Z

    move-result p0

    return p0
.end method

.method public static unit()Ljava/lang/String;
    .registers 1

    .line 56
    new-instance v0, Lfx/java/records35/Records35$Unit;

    invoke-direct {v0}, Lfx/java/records35/Records35$Unit;-><init>()V

    invoke-virtual {v0}, Lfx/java/records35/Records35$Unit;->toString()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method
