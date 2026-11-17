.class public final Lfw/Dec;
.super Ljava/lang/Object;
.source "Dec.java"


# static fields
.field private static final POOL:Ljava/lang/String; = "LEX]KXNON@ECDON^E_IBONYSDIONwpegoa`M_KXNON_DCDC^"


# direct methods
.method private constructor <init>()V
    .registers 1

    .line 14
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 15
    return-void
.end method

.method static byCaller(II)Ljava/lang/String;
    .registers 8
    .param p0, "off"    # I
    .param p1, "len"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "off",
            "len"
        }
    .end annotation

    .line 35
    if-ltz p0, :cond_2

    if-ltz p1, :cond_2

    const-string v0, "LEX]KXNON@ECDON^E_IBONYSDIONwpegoa`M_KXNON_DCDC^"

    invoke-virtual {v0}, Ljava/lang/String;->length()I

    move-result v1

    sub-int/2addr v1, p0

    if-gt p1, v1, :cond_2

    .line 38
    invoke-static {}, Ljava/lang/Thread;->currentThread()Ljava/lang/Thread;

    move-result-object v1

    invoke-virtual {v1}, Ljava/lang/Thread;->getStackTrace()[Ljava/lang/StackTraceElement;

    move-result-object v1

    .line 39
    .local v1, "frames":[Ljava/lang/StackTraceElement;
    array-length v2, v1

    const/4 v3, 0x2

    if-le v2, v3, :cond_0

    aget-object v2, v1, v3

    invoke-virtual {v2}, Ljava/lang/StackTraceElement;->getClassName()Ljava/lang/String;

    move-result-object v2

    invoke-virtual {v2}, Ljava/lang/String;->length()I

    move-result v2

    goto :goto_0

    :cond_0
    const/4 v2, 0x0

    .line 40
    .local v2, "key":I
    :goto_0
    new-array v3, p1, [C

    .line 41
    .local v3, "c":[C
    const/4 v4, 0x0

    .local v4, "i":I
    :goto_1
    if-ge v4, p1, :cond_1

    .line 42
    add-int v5, p0, v4

    invoke-virtual {v0, v5}, Ljava/lang/String;->charAt(I)C

    move-result v5

    xor-int/2addr v5, v2

    int-to-char v5, v5

    aput-char v5, v3, v4

    .line 41
    add-int/lit8 v4, v4, 0x1

    goto :goto_1

    .line 44
    .end local v4    # "i":I
    :cond_1
    new-instance v0, Ljava/lang/String;

    invoke-direct {v0, v3}, Ljava/lang/String;-><init>([C)V

    return-object v0

    .line 36
    .end local v1    # "frames":[Ljava/lang/StackTraceElement;
    .end local v2    # "key":I
    .end local v3    # "c":[C
    :cond_2
    new-instance v0, Ljava/lang/IllegalArgumentException;

    const-string v1, "range"

    invoke-direct {v0, v1}, Ljava/lang/IllegalArgumentException;-><init>(Ljava/lang/String;)V

    throw v0
.end method

.method static cat(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;
    .registers 3
    .param p0, "a"    # Ljava/lang/String;
    .param p1, "b"    # Ljava/lang/String;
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

    .line 49
    invoke-virtual {p0, p1}, Ljava/lang/String;->concat(Ljava/lang/String;)Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method static dec(II)Ljava/lang/String;
    .registers 6
    .param p0, "off"    # I
    .param p1, "len"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "off",
            "len"
        }
    .end annotation

    .line 19
    if-ltz p0, :cond_1

    if-ltz p1, :cond_1

    const-string v0, "LEX]KXNON@ECDON^E_IBONYSDIONwpegoa`M_KXNON_DCDC^"

    invoke-virtual {v0}, Ljava/lang/String;->length()I

    move-result v1

    sub-int/2addr v1, p0

    if-gt p1, v1, :cond_1

    .line 22
    new-array v1, p1, [C

    .line 23
    .local v1, "c":[C
    const/4 v2, 0x0

    .local v2, "i":I
    :goto_0
    if-ge v2, p1, :cond_0

    .line 24
    add-int v3, p0, v2

    invoke-virtual {v0, v3}, Ljava/lang/String;->charAt(I)C

    move-result v3

    xor-int/lit8 v3, v3, 0x2a

    int-to-char v3, v3

    aput-char v3, v1, v2

    .line 23
    add-int/lit8 v2, v2, 0x1

    goto :goto_0

    .line 26
    .end local v2    # "i":I
    :cond_0
    new-instance v0, Ljava/lang/String;

    invoke-direct {v0, v1}, Ljava/lang/String;-><init>([C)V

    return-object v0

    .line 20
    .end local v1    # "c":[C
    :cond_1
    new-instance v0, Ljava/lang/IllegalArgumentException;

    const-string v1, "range"

    invoke-direct {v0, v1}, Ljava/lang/IllegalArgumentException;-><init>(Ljava/lang/String;)V

    throw v0
.end method
