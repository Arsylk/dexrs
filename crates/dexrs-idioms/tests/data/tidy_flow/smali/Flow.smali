.class public Ltf/Flow;
.super Ljava/lang/Object;
.source "Flow.java"


# static fields
.field static sink:I


# instance fields
.field count:I

.field flag:Z


# direct methods
.method public constructor <init>()V
    .registers 1

    .line 4
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method static boxed(Ljava/lang/Boolean;)Ljava/lang/Boolean;
    .registers 1
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "b"
        }
    .end annotation

    .line 144
    invoke-virtual {p0}, Ljava/lang/Boolean;->booleanValue()Z

    move-result p0

    if-eqz p0, :cond_c

    const/4 p0, 0x1

    .line 145
    invoke-static {p0}, Ljava/lang/Boolean;->valueOf(Z)Ljava/lang/Boolean;

    move-result-object p0

    return-object p0

    :cond_c
    const/4 p0, 0x0

    .line 147
    invoke-static {p0}, Ljava/lang/Boolean;->valueOf(Z)Ljava/lang/Boolean;

    move-result-object p0

    return-object p0
.end method

.method static chain(III)I
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0
        }
        names = {
            "a",
            "b",
            "c"
        }
    .end annotation

    if-lez p0, :cond_5

    const/16 p0, 0xa

    goto :goto_11

    :cond_5
    if-lez p1, :cond_a

    const/16 p0, 0x14

    goto :goto_11

    :cond_a
    if-lez p2, :cond_f

    const/16 p0, 0x1e

    goto :goto_11

    :cond_f
    const/16 p0, 0x28

    .line 31
    :goto_11
    sput p0, Ltf/Flow;->sink:I

    mul-int/lit8 p0, p0, 0x2

    return p0
.end method

.method static copiedTail(II)I
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "x",
            "y"
        }
    .end annotation

    if-lez p0, :cond_c

    .line 48
    sget v0, Ltf/Flow;->sink:I

    add-int/lit8 v0, v0, 0x1

    sput v0, Ltf/Flow;->sink:I

    if-lez p1, :cond_c

    add-int/2addr p0, p1

    return p0

    :cond_c
    sub-int/2addr p0, p1

    .line 55
    sget p1, Ltf/Flow;->sink:I

    add-int/2addr p1, p0

    sput p1, Ltf/Flow;->sink:I

    return p0
.end method

.method static copies([II)I
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "a",
            "k"
        }
    .end annotation

    const/4 v0, 0x0

    .line 176
    :try_start_1
    aget v0, p0, v0

    add-int/2addr p1, v0

    const/4 v0, 0x1

    .line 178
    aget v0, p0, v0

    div-int/2addr p1, v0

    const/4 v0, 0x2

    .line 180
    aget p0, p0, v0
    :try_end_b
    .catch Ljava/lang/RuntimeException; {:try_start_1 .. :try_end_b} :catch_c

    add-int/2addr p1, p0

    :catch_c
    return p1
.end method

.method static elseAfterReturn(I)I
    .registers 2
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "x"
        }
    .end annotation

    if-nez p0, :cond_4

    const/4 p0, -0x1

    return p0

    :cond_4
    const/16 v0, 0x64

    .line 74
    div-int/2addr v0, p0

    add-int/2addr v0, p0

    return v0
.end method

.method static guard(I)I
    .registers 4
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "x"
        }
    .end annotation

    if-ltz p0, :cond_9

    mul-int/lit8 p0, p0, 0x2

    .line 65
    sput p0, Ltf/Flow;->sink:I

    add-int/lit8 p0, p0, 0x1

    return p0

    .line 62
    :cond_9
    new-instance v0, Ljava/lang/IllegalArgumentException;

    new-instance v1, Ljava/lang/StringBuilder;

    const-string v2, "negative "

    invoke-direct {v1, v2}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    invoke-virtual {v1, p0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    invoke-direct {v0, p0}, Ljava/lang/IllegalArgumentException;-><init>(Ljava/lang/String;)V

    throw v0
.end method

.method static isRight(I)Z
    .registers 2
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "deg"
        }
    .end annotation

    const/16 v0, 0x5a

    if-eq p0, v0, :cond_b

    const/16 v0, 0x10e

    if-ne p0, v0, :cond_9

    goto :goto_b

    :cond_9
    const/4 p0, 0x0

    return p0

    :cond_b
    :goto_b
    const/4 p0, 0x1

    return p0
.end method

.method static leading(I)I
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "n"
        }
    .end annotation

    const/4 v0, 0x0

    const/4 v1, 0x0

    :goto_2
    if-lt v0, p0, :cond_5

    return v1

    :cond_5
    add-int/2addr v1, v0

    add-int/lit8 v0, v0, 0x1

    goto :goto_2
.end method

.method static nan(DD)D
    .registers 5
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

    cmpg-double v0, p0, p2

    if-ltz v0, :cond_5

    return-wide p0

    :cond_5
    return-wide p2
.end method

.method static negated(II)I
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

    if-lt p0, p1, :cond_4

    sub-int/2addr p0, p1

    return p0

    :cond_4
    sub-int/2addr p1, p0

    return p1
.end method

.method static nestedTail(IZ)I
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "i",
            "g"
        }
    .end annotation

    const/16 v0, 0x5a

    if-eq p0, v0, :cond_8

    const/16 v0, 0x10e

    if-ne p0, v0, :cond_a

    :cond_8
    if-eqz p1, :cond_c

    :cond_a
    const/4 p1, 0x1

    goto :goto_d

    :cond_c
    const/4 p1, 0x2

    :goto_d
    add-int/2addr p1, p0

    return p1
.end method

.method static notBoth(ZZ)Z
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

    if-eqz p0, :cond_6

    if-eqz p1, :cond_6

    const/4 p0, 0x0

    return p0

    :cond_6
    const/4 p0, 0x1

    return p0
.end method

.method static select(Ljava/lang/Object;Z)Ljava/lang/String;
    .registers 2
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "o",
            "main"
        }
    .end annotation

    if-eqz p1, :cond_9

    .line 37
    instance-of p1, p0, Ljava/lang/String;

    if-eqz p1, :cond_9

    .line 38
    check-cast p0, Ljava/lang/String;

    goto :goto_b

    .line 40
    :cond_9
    const-string p0, "default"

    .line 42
    :goto_b
    invoke-virtual {p0}, Ljava/lang/String;->trim()Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method

.method static tailInTry([II)I
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "a",
            "i"
        }
    .end annotation

    .line 191
    :try_start_0
    aget v0, p0, p1

    if-lez v0, :cond_c

    add-int/lit8 v0, p1, 0x1

    .line 192
    aget v0, p0, v0

    if-lez v0, :cond_c

    const/4 p0, 0x1

    return p0

    :cond_c
    add-int/lit8 p1, p1, 0x2

    .line 197
    aget p0, p0, p1
    :try_end_10
    .catch Ljava/lang/ArrayIndexOutOfBoundsException; {:try_start_0 .. :try_end_10} :catch_11

    return p0

    :catch_11
    const/4 p0, -0x1

    return p0
.end method

.method static trailing(I)I
    .registers 2
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "n"
        }
    .end annotation

    const/4 v0, 0x0

    :cond_1
    add-int/2addr v0, p0

    add-int/lit8 p0, p0, -0x1

    if-gtz p0, :cond_1

    return v0
.end method

.method static withContinue(I)I
    .registers 4
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "n"
        }
    .end annotation

    const/4 v0, 0x0

    const/4 v1, 0x0

    :cond_2
    :goto_2
    add-int/lit8 v0, v0, 0x1

    .line 108
    rem-int/lit8 v2, v0, 0x3

    if-nez v2, :cond_9

    goto :goto_2

    :cond_9
    add-int/2addr v1, v0

    if-lt v0, p0, :cond_2

    return v1
.end method


# virtual methods
.method bump(I)V
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "by"
        }
    .end annotation

    .line 167
    iget v0, p0, Ltf/Flow;->count:I

    if-lez p1, :cond_8

    add-int/2addr v0, p1

    .line 164
    iput v0, p0, Ltf/Flow;->count:I

    return-void

    :cond_8
    add-int/lit8 v0, v0, -0x1

    .line 167
    iput v0, p0, Ltf/Flow;->count:I

    return-void
.end method

.method setFlag(I)V
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "x"
        }
    .end annotation

    const/4 v0, 0x3

    if-le p1, v0, :cond_7

    const/4 p1, 0x1

    .line 137
    iput-boolean p1, p0, Ltf/Flow;->flag:Z

    return-void

    :cond_7
    const/4 p1, 0x0

    .line 139
    iput-boolean p1, p0, Ltf/Flow;->flag:Z

    return-void
.end method
