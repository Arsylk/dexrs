.class public Lfx/java/types/Types;
.super Ljava/lang/Object;
.source "Types.java"


# static fields
.field public static sb:B

.field public static sc:C

.field public static sd:D

.field public static sf:F

.field public static si:I

.field public static sl:J

.field public static so:Ljava/lang/Object;

.field public static ss:S

.field public static sz:Z


# instance fields
.field public b:B

.field public c:C

.field public d:D

.field public f:F

.field public i:I

.field public ia:[I

.field public l:J

.field public la:[[J

.field public o:Ljava/lang/Object;

.field public s:S

.field public str:Ljava/lang/String;

.field public z:Z


# direct methods
.method public constructor <init>()V
    .registers 1

    .line 4
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method public static boolOps(ZZ)Z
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

    and-int v0, p0, p1

    or-int v1, p0, p1

    xor-int/2addr p1, p0

    xor-int/lit8 p0, p0, 0x1

    and-int/2addr p1, v1

    or-int/2addr p1, v0

    or-int/2addr p0, p1

    return p0
.end method

.method public static boxAll(ZBCSIJFD)[Ljava/lang/Object;
    .registers 10
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0,
            0x0,
            0x0,
            0x0,
            0x0,
            0x0
        }
        names = {
            "z",
            "b",
            "c",
            "s",
            "i",
            "l",
            "f",
            "d"
        }
    .end annotation

    .line 216
    invoke-static {p0}, Ljava/lang/Boolean;->valueOf(Z)Ljava/lang/Boolean;

    move-result-object p0

    invoke-static {p1}, Ljava/lang/Byte;->valueOf(B)Ljava/lang/Byte;

    move-result-object p1

    invoke-static {p2}, Ljava/lang/Character;->valueOf(C)Ljava/lang/Character;

    move-result-object p2

    invoke-static {p3}, Ljava/lang/Short;->valueOf(S)Ljava/lang/Short;

    move-result-object p3

    invoke-static {p4}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object p4

    invoke-static {p5, p6}, Ljava/lang/Long;->valueOf(J)Ljava/lang/Long;

    move-result-object p5

    invoke-static {p7}, Ljava/lang/Float;->valueOf(F)Ljava/lang/Float;

    move-result-object p6

    invoke-static {p8, p9}, Ljava/lang/Double;->valueOf(D)Ljava/lang/Double;

    move-result-object p7

    filled-new-array/range {p0 .. p7}, [Ljava/lang/Object;

    move-result-object p0

    return-object p0
.end method

.method public static byteOps(BB)B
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

    add-int v0, p0, p1

    int-to-byte v0, v0

    and-int/2addr p0, p1

    int-to-byte p0, p0

    xor-int/2addr p0, v0

    int-to-byte p0, p0

    return p0
.end method

.method public static casts(Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;)I
    .registers 4
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0,
            0x0
        }
        names = {
            "o",
            "p",
            "q",
            "r"
        }
    .end annotation

    .line 180
    check-cast p0, Ljava/lang/String;

    .line 181
    check-cast p1, Ljava/lang/CharSequence;

    .line 182
    check-cast p2, [I

    .line 183
    check-cast p3, [Ljava/lang/String;

    .line 184
    invoke-virtual {p0}, Ljava/lang/String;->length()I

    move-result p0

    invoke-interface {p1}, Ljava/lang/CharSequence;->length()I

    move-result p1

    add-int/2addr p0, p1

    array-length p1, p2

    add-int/2addr p0, p1

    array-length p1, p3

    add-int/2addr p0, p1

    return p0
.end method

.method public static chain(D)B
    .registers 2
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "x"
        }
    .end annotation

    double-to-float p0, p0

    float-to-long p0, p0

    long-to-int p0, p0

    int-to-byte p0, p0

    return p0
.end method

.method public static charOps(CC)C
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

    add-int/lit8 v0, p0, 0x1

    int-to-char v0, v0

    add-int/2addr v0, p1

    .line 134
    invoke-static {p0}, Ljava/lang/Character;->toUpperCase(C)C

    move-result p0

    add-int/2addr v0, p0

    int-to-char p0, v0

    return p0
.end method

.method public static classLiterals()[Ljava/lang/Class;
    .registers 3
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()[",
            "Ljava/lang/Class<",
            "*>;"
        }
    .end annotation

    const/16 v0, 0xb

    .line 189
    new-array v0, v0, [Ljava/lang/Class;

    const/4 v1, 0x0

    sget-object v2, Ljava/lang/Integer;->TYPE:Ljava/lang/Class;

    aput-object v2, v0, v1

    const/4 v1, 0x1

    sget-object v2, Ljava/lang/Long;->TYPE:Ljava/lang/Class;

    aput-object v2, v0, v1

    const/4 v1, 0x2

    sget-object v2, Ljava/lang/Boolean;->TYPE:Ljava/lang/Class;

    aput-object v2, v0, v1

    const/4 v1, 0x3

    sget-object v2, Ljava/lang/Void;->TYPE:Ljava/lang/Class;

    aput-object v2, v0, v1

    const/4 v1, 0x4

    const-class v2, Ljava/lang/String;

    aput-object v2, v0, v1

    const/4 v1, 0x5

    const-class v2, [I

    aput-object v2, v0, v1

    const/4 v1, 0x6

    const-class v2, [Lfx/java/types/Types;

    aput-object v2, v0, v1

    const/4 v1, 0x7

    const-class v2, Lfx/java/types/Types;

    aput-object v2, v0, v1

    const/16 v1, 0x8

    const-class v2, Ljava/lang/Object;

    aput-object v2, v0, v1

    const/16 v1, 0x9

    const-class v2, [[J

    aput-object v2, v0, v1

    const/16 v1, 0xa

    const-class v2, Ljava/lang/Runnable;

    aput-object v2, v0, v1

    return-object v0
.end method

.method public static copyStatic(Lfx/java/types/Types;)V
    .registers 12
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "from"
        }
    .end annotation

    .line 47
    iget-byte v0, p0, Lfx/java/types/Types;->b:B

    sput-byte v0, Lfx/java/types/Types;->sb:B

    .line 48
    iget-short v1, p0, Lfx/java/types/Types;->s:S

    sput-short v1, Lfx/java/types/Types;->ss:S

    .line 49
    iget-char v2, p0, Lfx/java/types/Types;->c:C

    sput-char v2, Lfx/java/types/Types;->sc:C

    .line 50
    iget-boolean v3, p0, Lfx/java/types/Types;->z:Z

    sput-boolean v3, Lfx/java/types/Types;->sz:Z

    .line 51
    iget v4, p0, Lfx/java/types/Types;->i:I

    sput v4, Lfx/java/types/Types;->si:I

    .line 52
    iget-wide v5, p0, Lfx/java/types/Types;->l:J

    sput-wide v5, Lfx/java/types/Types;->sl:J

    .line 53
    iget v7, p0, Lfx/java/types/Types;->f:F

    sput v7, Lfx/java/types/Types;->sf:F

    .line 54
    iget-wide v8, p0, Lfx/java/types/Types;->d:D

    sput-wide v8, Lfx/java/types/Types;->sd:D

    .line 55
    iget-object v10, p0, Lfx/java/types/Types;->o:Ljava/lang/Object;

    sput-object v10, Lfx/java/types/Types;->so:Ljava/lang/Object;

    .line 56
    iput-byte v0, p0, Lfx/java/types/Types;->b:B

    .line 57
    iput-short v1, p0, Lfx/java/types/Types;->s:S

    .line 58
    iput-char v2, p0, Lfx/java/types/Types;->c:C

    .line 59
    iput-boolean v3, p0, Lfx/java/types/Types;->z:Z

    .line 60
    iput v4, p0, Lfx/java/types/Types;->i:I

    .line 61
    iput-wide v5, p0, Lfx/java/types/Types;->l:J

    .line 62
    iput v7, p0, Lfx/java/types/Types;->f:F

    .line 63
    iput-wide v8, p0, Lfx/java/types/Types;->d:D

    .line 64
    iput-object v10, p0, Lfx/java/types/Types;->o:Ljava/lang/Object;

    return-void
.end method

.method public static covariant([Ljava/lang/String;)[Ljava/lang/Object;
    .registers 1
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "xs"
        }
    .end annotation

    return-object p0
.end method

.method public static fromDouble(D)D
    .registers 7
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "x"
        }
    .end annotation

    double-to-int v0, p0

    double-to-long v1, p0

    double-to-float p0, p0

    int-to-long v3, v0

    add-long/2addr v3, v1

    long-to-float p1, v3

    add-float/2addr p1, p0

    float-to-double p0, p1

    return-wide p0
.end method

.method public static fromFloat(F)D
    .registers 8
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "x"
        }
    .end annotation

    float-to-int v0, p0

    float-to-long v1, p0

    float-to-double v3, p0

    int-to-long v5, v0

    add-long/2addr v5, v1

    long-to-double v0, v5

    add-double/2addr v0, v3

    return-wide v0
.end method

.method public static fromLong(J)D
    .registers 4
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "x"
        }
    .end annotation

    long-to-int v0, p0

    long-to-float v1, p0

    long-to-double p0, p0

    int-to-float v0, v0

    add-float/2addr v0, v1

    float-to-double v0, v0

    add-double/2addr v0, p0

    return-wide v0
.end method

.method public static implicit(BSCIF)J
    .registers 7
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0,
            0x0,
            0x0
        }
        names = {
            "b",
            "s",
            "c",
            "i",
            "f"
        }
    .end annotation

    int-to-long v0, p0

    int-to-long p0, p1

    add-long/2addr v0, p0

    int-to-long p0, p2

    add-long/2addr v0, p0

    int-to-float p0, p3

    mul-float/2addr p0, p4

    float-to-double p0, p0

    double-to-long p0, p0

    add-long/2addr v0, p0

    return-wide v0
.end method

.method public static instanceTests(Ljava/lang/Object;)I
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "o"
        }
    .end annotation

    .line 160
    instance-of v0, p0, Ljava/lang/String;

    .line 163
    instance-of v1, p0, Ljava/lang/CharSequence;

    if-eqz v1, :cond_0

    or-int/lit8 v0, v0, 0x2

    .line 166
    :cond_0
    instance-of v1, p0, [I

    if-eqz v1, :cond_1

    or-int/lit8 v0, v0, 0x4

    .line 169
    :cond_1
    instance-of v1, p0, [Ljava/lang/Object;

    if-eqz v1, :cond_2

    or-int/lit8 v0, v0, 0x8

    .line 172
    :cond_2
    instance-of p0, p0, Lfx/java/types/Types;

    if-eqz p0, :cond_3

    or-int/lit8 p0, v0, 0x10

    return p0

    :cond_3
    return v0
.end method

.method public static interleaved(IJID)D
    .registers 8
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

    add-int/lit8 p0, p0, 0x1

    int-to-long v0, p0

    add-long/2addr p1, v0

    add-int/lit8 p3, p3, 0x2

    int-to-double v0, p3

    add-double/2addr p4, v0

    int-to-long v0, p3

    mul-long/2addr p1, v0

    long-to-double p1, p1

    add-double/2addr p4, p1

    int-to-double p0, p0

    add-double/2addr p4, p0

    return-wide p4
.end method

.method public static narrowInt(I)I
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "x"
        }
    .end annotation

    int-to-byte v0, p0

    int-to-char v1, p0

    int-to-short p0, p0

    add-int/2addr v0, v1

    add-int/2addr v0, p0

    return v0
.end method

.method public static nulls(Z)Ljava/lang/String;
    .registers 1
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "f"
        }
    .end annotation

    .line 233
    const-string p0, "null"

    return-object p0
.end method

.method public static oddPairs(IJIDJ)J
    .registers 8
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0,
            0x0,
            0x0
        }
        names = {
            "a",
            "b",
            "c",
            "d",
            "e"
        }
    .end annotation

    add-long/2addr p1, p6

    const-wide/high16 p6, 0x4000000000000000L    # 2.0

    mul-double/2addr p4, p6

    add-int/2addr p0, p3

    double-to-long p3, p4

    add-long/2addr p1, p3

    int-to-long p3, p0

    add-long/2addr p1, p3

    return-wide p1
.end method

.method public static shortOps(SS)S
    .registers 2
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

    mul-int/2addr p1, p0

    shr-int/lit8 p0, p0, 0x1

    sub-int/2addr p1, p0

    int-to-short p0, p1

    return p0
.end method

.method public static specials(I)D
    .registers 5
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "x"
        }
    .end annotation

    const-wide/high16 v0, 0x7ff8000000000000L    # Double.NaN

    int-to-double v2, p0

    add-double/2addr v0, v2

    return-wide v0
.end method

.method public static unboxAll(Ljava/lang/Boolean;Ljava/lang/Byte;Ljava/lang/Character;Ljava/lang/Short;Ljava/lang/Integer;Ljava/lang/Long;Ljava/lang/Float;Ljava/lang/Double;)D
    .registers 8
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0,
            0x0,
            0x0,
            0x0,
            0x0,
            0x0
        }
        names = {
            "z",
            "b",
            "c",
            "s",
            "i",
            "l",
            "f",
            "d"
        }
    .end annotation

    .line 220
    invoke-virtual {p0}, Ljava/lang/Boolean;->booleanValue()Z

    move-result p0

    invoke-virtual {p1}, Ljava/lang/Byte;->byteValue()B

    move-result p1

    add-int/2addr p0, p1

    invoke-virtual {p2}, Ljava/lang/Character;->charValue()C

    move-result p1

    add-int/2addr p0, p1

    invoke-virtual {p3}, Ljava/lang/Short;->shortValue()S

    move-result p1

    add-int/2addr p0, p1

    invoke-virtual {p4}, Ljava/lang/Integer;->intValue()I

    move-result p1

    add-int/2addr p0, p1

    int-to-long p0, p0

    invoke-virtual {p5}, Ljava/lang/Long;->longValue()J

    move-result-wide p2

    add-long/2addr p0, p2

    long-to-float p0, p0

    invoke-virtual {p6}, Ljava/lang/Float;->floatValue()F

    move-result p1

    add-float/2addr p0, p1

    float-to-double p0, p0

    invoke-virtual {p7}, Ljava/lang/Double;->doubleValue()D

    move-result-wide p2

    add-double/2addr p0, p2

    return-wide p0
.end method

.method public static unsigned(BCS)I
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0
        }
        names = {
            "b",
            "c",
            "s"
        }
    .end annotation

    and-int/lit16 p0, p0, 0xff

    add-int/2addr p0, p1

    const p1, 0xffff

    and-int/2addr p1, p2

    add-int/2addr p0, p1

    return p0
.end method

.method public static widenInt(I)D
    .registers 6
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "x"
        }
    .end annotation

    int-to-long v0, p0

    int-to-float v2, p0

    int-to-double v3, p0

    long-to-float p0, v0

    add-float/2addr p0, v2

    float-to-double v0, p0

    add-double/2addr v0, v3

    return-wide v0
.end method


# virtual methods
.method public compoundNarrow(I)V
    .registers 6
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "x"
        }
    .end annotation

    .line 139
    iget-byte v0, p0, Lfx/java/types/Types;->b:B

    add-int/2addr v0, p1

    int-to-byte v0, v0

    iput-byte v0, p0, Lfx/java/types/Types;->b:B

    .line 140
    iget-short v0, p0, Lfx/java/types/Types;->s:S

    sub-int/2addr v0, p1

    int-to-short v0, v0

    iput-short v0, p0, Lfx/java/types/Types;->s:S

    .line 141
    iget-char v0, p0, Lfx/java/types/Types;->c:C

    mul-int/lit8 v0, v0, 0x2

    int-to-char v0, v0

    iput-char v0, p0, Lfx/java/types/Types;->c:C

    .line 142
    iget v0, p0, Lfx/java/types/Types;->i:I

    shl-int/2addr v0, p1

    iput v0, p0, Lfx/java/types/Types;->i:I

    .line 143
    iget-wide v0, p0, Lfx/java/types/Types;->l:J

    int-to-long v2, p1

    or-long/2addr v0, v2

    iput-wide v0, p0, Lfx/java/types/Types;->l:J

    .line 144
    iget v0, p0, Lfx/java/types/Types;->f:F

    int-to-float v1, p1

    div-float/2addr v0, v1

    iput v0, p0, Lfx/java/types/Types;->f:F

    .line 145
    iget-wide v0, p0, Lfx/java/types/Types;->d:D

    int-to-double v2, p1

    rem-double/2addr v0, v2

    iput-wide v0, p0, Lfx/java/types/Types;->d:D

    return-void
.end method

.method public copyInstance(Lfx/java/types/Types;)V
    .registers 4
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "other"
        }
    .end annotation

    .line 31
    iget-byte v0, p1, Lfx/java/types/Types;->b:B

    iput-byte v0, p0, Lfx/java/types/Types;->b:B

    .line 32
    iget-short v0, p1, Lfx/java/types/Types;->s:S

    iput-short v0, p0, Lfx/java/types/Types;->s:S

    .line 33
    iget-char v0, p1, Lfx/java/types/Types;->c:C

    iput-char v0, p0, Lfx/java/types/Types;->c:C

    .line 34
    iget-boolean v0, p1, Lfx/java/types/Types;->z:Z

    iput-boolean v0, p0, Lfx/java/types/Types;->z:Z

    .line 35
    iget v0, p1, Lfx/java/types/Types;->i:I

    iput v0, p0, Lfx/java/types/Types;->i:I

    .line 36
    iget-wide v0, p1, Lfx/java/types/Types;->l:J

    iput-wide v0, p0, Lfx/java/types/Types;->l:J

    .line 37
    iget v0, p1, Lfx/java/types/Types;->f:F

    iput v0, p0, Lfx/java/types/Types;->f:F

    .line 38
    iget-wide v0, p1, Lfx/java/types/Types;->d:D

    iput-wide v0, p0, Lfx/java/types/Types;->d:D

    .line 39
    iget-object v0, p1, Lfx/java/types/Types;->o:Ljava/lang/Object;

    iput-object v0, p0, Lfx/java/types/Types;->o:Ljava/lang/Object;

    .line 40
    iget-object v0, p1, Lfx/java/types/Types;->str:Ljava/lang/String;

    iput-object v0, p0, Lfx/java/types/Types;->str:Ljava/lang/String;

    .line 41
    iget-object v0, p1, Lfx/java/types/Types;->ia:[I

    iput-object v0, p0, Lfx/java/types/Types;->ia:[I

    .line 42
    iget-object p1, p1, Lfx/java/types/Types;->la:[[J

    iput-object p1, p0, Lfx/java/types/Types;->la:[[J

    return-void
.end method
