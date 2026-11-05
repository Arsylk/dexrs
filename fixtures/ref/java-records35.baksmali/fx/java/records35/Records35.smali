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

    .line 13
    return-void
.end method

.method public static describe(Ljava/lang/String;)Ljava/lang/String;
    .registers 2
    .param p0, "tag"    # Ljava/lang/String;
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

    move-result-object v0

    invoke-virtual {v0}, Lfx/java/records35/Records35$Tagged;->toString()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public static hash(Ljava/lang/String;J)I
    .registers 5
    .param p0, "tag"    # Ljava/lang/String;
    .param p1, "stamp"    # J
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

    move-result v1

    if-ne v0, v1, :cond_0

    const/4 v0, 0x1

    goto :goto_0

    :cond_0
    const/4 v0, 0x0

    :goto_0
    return v0
.end method

.method public static rangeLength(II)I
    .registers 3
    .param p0, "start"    # I
    .param p1, "end"    # I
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

    move-result v0

    return v0
.end method

.method public static rangesEqual(II)Z
    .registers 4
    .param p0, "a"    # I
    .param p1, "b"    # I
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

    move-result v0

    return v0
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
