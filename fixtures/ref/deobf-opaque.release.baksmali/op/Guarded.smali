.class public final Lop/Guarded;
.super Ljava/lang/Object;
.source "Guarded.java"


# static fields
.field private static $10:I = 0x0

.field private static $11:I = 0x1

.field private static $12:I = 0x1

.field private static $20:I = 0x0

.field private static $21:I = 0x1

.field private static KEY:J

.field private static LOOP:[C

.field private static POOL:[C


# direct methods
.method static constructor <clinit>()V
    .registers 3

    .line 28
    invoke-static {}, Lop/Guarded;->init$0()V

    const/4 v0, 0x4

    .line 29
    new-array v0, v0, [C

    sput-object v0, Lop/Guarded;->LOOP:[C

    const/4 v0, 0x0

    .line 30
    :goto_0
    sget-object v1, Lop/Guarded;->LOOP:[C

    array-length v2, v1

    if-ge v0, v2, :cond_0

    add-int/lit8 v2, v0, 0x61

    int-to-char v2, v2

    .line 31
    aput-char v2, v1, v0

    add-int/lit8 v0, v0, 0x1

    goto :goto_0

    :cond_0
    return-void
.end method

.method public constructor <init>()V
    .registers 1

    .line 17
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method private static a(CII[Ljava/lang/Object;)V
    .registers 13
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0,
            0x0
        }
        names = {
            "c",
            "n",
            "off",
            "out"
        }
    .end annotation

    .line 48
    new-array v0, p1, [J

    .line 49
    sget v1, Lop/Guarded;->$11:I

    add-int/lit8 v1, v1, 0x53

    rem-int/lit16 v1, v1, 0x80

    sput v1, Lop/Guarded;->$10:I

    const/4 v1, 0x0

    const/4 v2, 0x0

    :goto_0
    if-ge v2, p1, :cond_1

    .line 51
    sget v3, Lop/Guarded;->$11:I

    add-int/lit8 v3, v3, 0x3f

    .line 52
    rem-int/lit16 v4, v3, 0x80

    sput v4, Lop/Guarded;->$10:I

    .line 53
    rem-int/lit8 v3, v3, 0x2

    if-eqz v3, :cond_0

    move v2, p1

    goto :goto_1

    .line 56
    :cond_0
    sget-object v3, Lop/Guarded;->POOL:[C

    add-int v4, p2, v2

    aget-char v3, v3, v4

    int-to-long v3, v3

    sget-wide v5, Lop/Guarded;->KEY:J

    xor-long/2addr v3, v5

    long-to-int v4, v3

    int-to-char v3, v4

    int-to-long v3, v3

    int-to-long v5, v2

    const-wide v7, -0x88b98f6d1c08ae4L

    mul-long v5, v5, v7

    xor-long/2addr v3, v5

    int-to-long v5, p0

    xor-long/2addr v3, v5

    aput-wide v3, v0, v2

    :goto_1
    add-int/lit8 v2, v2, 0x1

    goto :goto_0

    .line 59
    :cond_1
    new-array p0, p1, [C

    const/4 p2, 0x0

    :goto_2
    if-ge p2, p1, :cond_2

    .line 61
    aget-wide v2, v0, p2

    long-to-int v3, v2

    int-to-char v2, v3

    aput-char v2, p0, p2

    .line 62
    sget v2, Lop/Guarded;->$10:I

    add-int/lit8 v2, v2, 0x6f

    rem-int/lit16 v2, v2, 0x80

    sput v2, Lop/Guarded;->$11:I

    add-int/lit8 p2, p2, 0x1

    goto :goto_2

    .line 64
    :cond_2
    new-instance p1, Ljava/lang/String;

    invoke-direct {p1, p0}, Ljava/lang/String;-><init>([C)V

    aput-object p1, p3, v1

    return-void
.end method

.method private static b(CII[Ljava/lang/Object;)V
    .registers 10
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0,
            0x0
        }
        names = {
            "c",
            "n",
            "off",
            "out"
        }
    .end annotation

    .line 106
    new-array v0, p1, [C

    const/4 v1, 0x0

    const/4 v2, 0x0

    :goto_0
    if-ge v2, p1, :cond_1

    .line 108
    sget v3, Lop/Guarded;->$12:I

    add-int/lit8 v3, v3, 0x3f

    .line 109
    rem-int/lit8 v4, v3, 0x2

    if-eqz v4, :cond_0

    move v2, p1

    goto :goto_1

    .line 112
    :cond_0
    sget-object v4, Lop/Guarded;->POOL:[C

    add-int v5, p2, v2

    aget-char v4, v4, v5

    xor-int/2addr v4, p0

    int-to-char v4, v4

    aput-char v4, v0, v2

    .line 114
    :goto_1
    rem-int/lit16 v3, v3, 0x80

    sput v3, Lop/Guarded;->$12:I

    add-int/lit8 v2, v2, 0x1

    goto :goto_0

    .line 116
    :cond_1
    new-instance p0, Ljava/lang/String;

    invoke-direct {p0, v0}, Ljava/lang/String;-><init>([C)V

    aput-object p0, p3, v1

    return-void
.end method

.method public static brokenParity()Ljava/lang/String;
    .registers 4

    const/4 v0, 0x1

    .line 149
    new-array v0, v0, [Ljava/lang/Object;

    const/16 v1, 0x78

    const/4 v2, 0x3

    const/4 v3, 0x0

    .line 150
    invoke-static {v1, v2, v3, v0}, Lop/Guarded;->d(CII[Ljava/lang/Object;)V

    .line 151
    aget-object v0, v0, v3

    check-cast v0, Ljava/lang/String;

    return-object v0
.end method

.method public static bump()V
    .registers 1

    .line 145
    sget v0, Lop/Guarded;->$20:I

    add-int/lit8 v0, v0, 0x2

    sput v0, Lop/Guarded;->$21:I

    return-void
.end method

.method private static d(CII[Ljava/lang/Object;)V
    .registers 10
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0,
            0x0
        }
        names = {
            "c",
            "n",
            "off",
            "out"
        }
    .end annotation

    .line 131
    new-array v0, p1, [C

    const/4 v1, 0x0

    const/4 v2, 0x0

    :goto_0
    if-ge v2, p1, :cond_1

    .line 133
    sget v3, Lop/Guarded;->$21:I

    add-int/lit8 v3, v3, 0x3f

    .line 134
    rem-int/lit8 v4, v3, 0x2

    if-eqz v4, :cond_0

    move v2, p1

    goto :goto_1

    .line 137
    :cond_0
    sget-object v4, Lop/Guarded;->POOL:[C

    add-int v5, p2, v2

    aget-char v4, v4, v5

    xor-int/2addr v4, p0

    int-to-char v4, v4

    aput-char v4, v0, v2

    .line 139
    :goto_1
    rem-int/lit16 v3, v3, 0x80

    sput v3, Lop/Guarded;->$20:I

    add-int/lit8 v2, v2, 0x1

    goto :goto_0

    .line 141
    :cond_1
    new-instance p0, Ljava/lang/String;

    invoke-direct {p0, v0}, Ljava/lang/String;-><init>([C)V

    aput-object p0, p3, v1

    return-void
.end method

.method private static e(I[Ljava/lang/Object;)V
    .registers 6
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "n",
            "out"
        }
    .end annotation

    .line 155
    new-array v0, p0, [C

    const/4 v1, 0x0

    const/4 v2, 0x0

    :goto_0
    if-ge v2, p0, :cond_0

    .line 157
    sget-object v3, Lop/Guarded;->LOOP:[C

    aget-char v3, v3, v2

    aput-char v3, v0, v2

    add-int/lit8 v2, v2, 0x1

    goto :goto_0

    .line 159
    :cond_0
    new-instance p0, Ljava/lang/String;

    invoke-direct {p0, v0}, Ljava/lang/String;-><init>([C)V

    aput-object p0, p1, v1

    return-void
.end method

.method public static escapingSlot([Ljava/lang/Object;I)V
    .registers 8
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "box",
            "n"
        }
    .end annotation

    const/4 v0, 0x1

    .line 88
    new-array v1, v0, [Ljava/lang/Object;

    .line 89
    const-string v2, ""

    invoke-static {v2}, Landroid/text/TextUtils;->getTrimmedLength(Ljava/lang/CharSequence;)I

    move-result v2

    const v3, 0xa1b5

    add-int/2addr v2, v3

    int-to-char v2, v2

    invoke-static {}, Landroid/view/ViewConfiguration;->getTouchSlop()I

    move-result v3

    shr-int/lit8 v3, v3, 0x8

    rsub-int/lit8 v3, v3, 0x6

    const/4 v4, 0x0

    invoke-static {v4}, Landroid/graphics/Color;->blue(I)I

    move-result v5

    invoke-static {v2, v3, v5, v1}, Lop/Guarded;->a(CII[Ljava/lang/Object;)V

    .line 90
    new-array p1, p1, [I

    .line 91
    aput-object p1, p0, v4

    const/4 v2, 0x7

    .line 92
    aput v2, p1, v4

    .line 93
    aget-object p1, v1, v4

    check-cast p1, Ljava/lang/String;

    invoke-virtual {p1}, Ljava/lang/String;->intern()Ljava/lang/String;

    move-result-object p1

    aput-object p1, p0, v0

    return-void
.end method

.method static init$0()V
    .registers 4

    const/16 v0, 0x1d

    .line 37
    new-array v1, v0, [C

    .line 39
    :try_start_0
    const-string v2, "G\u00b02\u00b0\u00ad\u0094\u0018\u00fc\u0093\u00db\u000en\u00e5\u00ee\u0090\u00f3\u000f\u00d1\u00ba\u00b11\u009e\u00acc[F\u00e6H\u0093[\u000cu\u00b9\u000f26\u00af\u00ccX\u00e5\u00d5\u00c3N\u00a6\u00fb\u00a6u\u001f\u00ee_\u009b\u000c\u0014,\u0081\u00cd:\u00e9"

    const-string v3, "ISO-8859-1"

    invoke-virtual {v2, v3}, Ljava/lang/String;->getBytes(Ljava/lang/String;)[B

    move-result-object v2

    invoke-static {v2}, Ljava/nio/ByteBuffer;->wrap([B)Ljava/nio/ByteBuffer;

    move-result-object v2

    invoke-virtual {v2}, Ljava/nio/ByteBuffer;->asCharBuffer()Ljava/nio/CharBuffer;

    move-result-object v2

    const/4 v3, 0x0

    invoke-virtual {v2, v1, v3, v0}, Ljava/nio/CharBuffer;->get([CII)Ljava/nio/CharBuffer;

    .line 40
    sput-object v1, Lop/Guarded;->POOL:[C

    const-wide v0, 0x5deece66dL

    .line 41
    sput-wide v0, Lop/Guarded;->KEY:J
    :try_end_0
    .catch Ljava/io/UnsupportedEncodingException; {:try_start_0 .. :try_end_0} :catch_0

    return-void

    :catch_0
    move-exception v0

    .line 43
    new-instance v1, Ljava/lang/IllegalStateException;

    invoke-direct {v1, v0}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/Throwable;)V

    throw v1
.end method

.method private static l([II[Ljava/lang/Object;)V
    .registers 8
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0
        }
        names = {
            "data",
            "n",
            "out"
        }
    .end annotation

    .line 185
    new-array v0, p1, [C

    const/4 v1, 0x0

    const/4 v2, 0x0

    :goto_0
    if-ge v2, p1, :cond_0

    .line 187
    aget v3, p0, v2

    invoke-static {v2}, Lop/Leaky;->f(I)I

    move-result v4

    sub-int/2addr v3, v4

    int-to-char v3, v3

    aput-char v3, v0, v2

    add-int/lit8 v2, v2, 0x1

    goto :goto_0

    .line 189
    :cond_0
    new-instance p0, Ljava/lang/String;

    invoke-direct {p0, v0}, Ljava/lang/String;-><init>([C)V

    aput-object p0, p2, v1

    return-void
.end method

.method public static leakySingleton()Ljava/lang/String;
    .registers 5

    const/4 v0, 0x1

    .line 194
    new-array v0, v0, [Ljava/lang/Object;

    const/16 v1, 0x68

    const/16 v2, 0x73

    const/16 v3, 0x71

    const/16 v4, 0x6b

    .line 195
    filled-new-array {v3, v4, v1, v2}, [I

    move-result-object v1

    const/4 v2, 0x4

    invoke-static {v1, v2, v0}, Lop/Guarded;->l([II[Ljava/lang/Object;)V

    const/4 v1, 0x0

    .line 196
    aget-object v0, v0, v1

    check-cast v0, Ljava/lang/String;

    return-object v0
.end method

.method public static loopPool()Ljava/lang/String;
    .registers 2

    const/4 v0, 0x1

    .line 163
    new-array v0, v0, [Ljava/lang/Object;

    const/4 v1, 0x4

    .line 164
    invoke-static {v1, v0}, Lop/Guarded;->e(I[Ljava/lang/Object;)V

    const/4 v1, 0x0

    .line 165
    aget-object v0, v0, v1

    check-cast v0, Ljava/lang/String;

    return-object v0
.end method

.method public static notOpaque()Ljava/lang/String;
    .registers 5

    const/4 v0, 0x1

    .line 100
    new-array v0, v0, [Ljava/lang/Object;

    .line 101
    invoke-static {}, Landroid/os/SystemClock;->uptimeMillis()J

    move-result-wide v1

    const-wide/16 v3, 0x7

    rem-long/2addr v1, v3

    long-to-int v2, v1

    int-to-char v1, v2

    const/4 v2, 0x6

    const/4 v3, 0x0

    invoke-static {v1, v2, v3, v0}, Lop/Guarded;->a(CII[Ljava/lang/Object;)V

    .line 102
    aget-object v0, v0, v3

    check-cast v0, Ljava/lang/String;

    return-object v0
.end method

.method public static observedCounter()Ljava/lang/String;
    .registers 4

    const/4 v0, 0x1

    .line 125
    new-array v0, v0, [Ljava/lang/Object;

    const/16 v1, 0x78

    const/4 v2, 0x3

    const/4 v3, 0x0

    .line 126
    invoke-static {v1, v2, v3, v0}, Lop/Guarded;->b(CII[Ljava/lang/Object;)V

    .line 127
    aget-object v0, v0, v3

    check-cast v0, Ljava/lang/String;

    return-object v0
.end method

.method public static peek()I
    .registers 1

    .line 121
    sget v0, Lop/Guarded;->$12:I

    return v0
.end method

.method private static s([II[Ljava/lang/Object;)V
    .registers 8
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0
        }
        names = {
            "data",
            "n",
            "out"
        }
    .end annotation

    .line 171
    new-array v0, p1, [C

    const/4 v1, 0x0

    const/4 v2, 0x0

    :goto_0
    if-ge v2, p1, :cond_0

    .line 173
    aget v3, p0, v2

    invoke-static {v2}, Lop/Sbox;->f(I)I

    move-result v4

    sub-int/2addr v3, v4

    int-to-char v3, v3

    aput-char v3, v0, v2

    add-int/lit8 v2, v2, 0x1

    goto :goto_0

    .line 175
    :cond_0
    new-instance p0, Ljava/lang/String;

    invoke-direct {p0, v0}, Ljava/lang/String;-><init>([C)V

    aput-object p0, p2, v1

    return-void
.end method

.method public static use1()Ljava/lang/String;
    .registers 5

    const/4 v0, 0x1

    .line 68
    new-array v0, v0, [Ljava/lang/Object;

    .line 69
    const-string v1, ""

    invoke-static {v1}, Landroid/text/TextUtils;->getTrimmedLength(Ljava/lang/CharSequence;)I

    move-result v1

    const v2, 0xa1b5

    add-int/2addr v1, v2

    int-to-char v1, v1

    invoke-static {}, Landroid/view/ViewConfiguration;->getTouchSlop()I

    move-result v2

    shr-int/lit8 v2, v2, 0x8

    rsub-int/lit8 v2, v2, 0x6

    const/4 v3, 0x0

    invoke-static {v3}, Landroid/graphics/Color;->blue(I)I

    move-result v4

    invoke-static {v1, v2, v4, v0}, Lop/Guarded;->a(CII[Ljava/lang/Object;)V

    .line 70
    aget-object v0, v0, v3

    check-cast v0, Ljava/lang/String;

    invoke-virtual {v0}, Ljava/lang/String;->intern()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public static use2()Ljava/lang/String;
    .registers 4

    const/4 v0, 0x1

    .line 74
    new-array v0, v0, [Ljava/lang/Object;

    .line 76
    invoke-static {}, Landroid/view/KeyEvent;->getModifierMetaStateMask()I

    move-result v1

    int-to-byte v1, v1

    add-int/lit16 v1, v1, 0x3e8

    int-to-char v1, v1

    const-string v2, ""

    const/16 v3, 0x30

    invoke-static {v2, v3}, Landroid/text/TextUtils;->indexOf(Ljava/lang/CharSequence;C)I

    move-result v2

    rsub-int/lit8 v2, v2, 0x5

    const/4 v3, 0x7

    invoke-static {v1, v3, v2, v0}, Lop/Guarded;->a(CII[Ljava/lang/Object;)V

    const/4 v1, 0x0

    .line 77
    aget-object v0, v0, v1

    check-cast v0, Ljava/lang/String;

    invoke-virtual {v0}, Ljava/lang/String;->intern()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public static use3()Ljava/lang/String;
    .registers 5

    const/4 v0, 0x1

    .line 81
    new-array v0, v0, [Ljava/lang/Object;

    const/4 v1, 0x0

    .line 82
    invoke-static {v1, v1, v1}, Landroid/graphics/Color;->rgb(III)I

    move-result v2

    const v3, 0x1000044

    add-int/2addr v2, v3

    int-to-char v2, v2

    invoke-static {}, Landroid/view/ViewConfiguration;->getDoubleTapTimeout()I

    move-result v3

    shr-int/lit8 v3, v3, 0x10

    rsub-int/lit8 v3, v3, 0x10

    const/16 v4, 0xd

    invoke-static {v2, v3, v4, v0}, Lop/Guarded;->a(CII[Ljava/lang/Object;)V

    .line 83
    aget-object v0, v0, v1

    check-cast v0, Ljava/lang/String;

    invoke-virtual {v0}, Ljava/lang/String;->intern()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public static use4()Ljava/lang/String;
    .registers 3

    const/4 v0, 0x1

    .line 179
    new-array v0, v0, [Ljava/lang/Object;

    const/4 v1, 0x7

    .line 180
    new-array v2, v1, [I

    fill-array-data v2, :array_0

    invoke-static {v2, v1, v0}, Lop/Guarded;->s([II[Ljava/lang/Object;)V

    const/4 v1, 0x0

    .line 181
    aget-object v0, v0, v1

    check-cast v0, Ljava/lang/String;

    invoke-virtual {v0}, Ljava/lang/String;->intern()Ljava/lang/String;

    move-result-object v0

    return-object v0

    :array_0
    .array-data 4
        0x8d
        0x80
        0x8f
        0x9c
        0x4b
        0x91
        0x8f
    .end array-data
.end method
