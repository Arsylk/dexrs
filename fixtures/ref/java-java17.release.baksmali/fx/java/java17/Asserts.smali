.class public final Lfx/java/java17/Asserts;
.super Ljava/lang/Object;
.source "Asserts.java"


# annotations
.annotation system Ldalvik/annotation/MemberClasses;
    value = {
        Lfx/java/java17/Asserts$Counter;
    }
.end annotation


# static fields
.field static final synthetic $assertionsDisabled:Z


# direct methods
.method static constructor <clinit>()V
    .registers 1

    .line 8
    const-class v0, Lfx/java/java17/Asserts;

    invoke-virtual {v0}, Ljava/lang/Class;->desiredAssertionStatus()Z

    move-result v0

    xor-int/lit8 v0, v0, 0x1

    sput-boolean v0, Lfx/java/java17/Asserts;->$assertionsDisabled:Z

    return-void
.end method

.method private constructor <init>()V
    .registers 1

    .line 10
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method public static checkedDivide(II)I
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

    .line 14
    sget-boolean v0, Lfx/java/java17/Asserts;->$assertionsDisabled:Z

    if-nez v0, :cond_1

    if-eqz p1, :cond_0

    goto :goto_0

    :cond_0
    new-instance p0, Ljava/lang/AssertionError;

    const-string p1, "divide by zero"

    invoke-direct {p0, p1}, Ljava/lang/AssertionError;-><init>(Ljava/lang/Object;)V

    throw p0

    :cond_1
    :goto_0
    if-nez p1, :cond_2

    const/4 p0, 0x0

    return p0

    .line 15
    :cond_2
    div-int/2addr p0, p1

    return p0
.end method

.method public static count(II)I
    .registers 5
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "start",
            "steps"
        }
    .end annotation

    .line 62
    new-instance v0, Lfx/java/java17/Asserts$Counter;

    invoke-direct {v0, p0}, Lfx/java/java17/Asserts$Counter;-><init>(I)V

    const/4 v1, 0x0

    :goto_0
    and-int/lit8 v2, p1, 0xf

    if-ge v1, v2, :cond_0

    .line 65
    invoke-virtual {v0}, Lfx/java/java17/Asserts$Counter;->next()I

    move-result p0

    add-int/lit8 v1, v1, 0x1

    goto :goto_0

    :cond_0
    return p0
.end method

.method public static inLoop(I)J
    .registers 6
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "n"
        }
    .end annotation

    const-wide/16 v0, 0x0

    const/4 v2, 0x0

    :goto_0
    and-int/lit8 v3, p0, 0x1f

    if-ge v2, v3, :cond_2

    .line 40
    sget-boolean v3, Lfx/java/java17/Asserts;->$assertionsDisabled:Z

    if-nez v3, :cond_1

    if-ltz v2, :cond_0

    goto :goto_1

    :cond_0
    new-instance p0, Ljava/lang/AssertionError;

    new-instance v0, Ljava/lang/StringBuilder;

    const-string v1, "negative index "

    invoke-direct {v0, v1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    invoke-direct {p0, v0}, Ljava/lang/AssertionError;-><init>(Ljava/lang/Object;)V

    throw p0

    :cond_1
    :goto_1
    int-to-long v3, v2

    mul-long/2addr v3, v3

    add-long/2addr v0, v3

    add-int/lit8 v2, v2, 0x1

    goto :goto_0

    :cond_2
    return-wide v0
.end method

.method public static intMessage(I)Ljava/lang/String;
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "x"
        }
    .end annotation

    .line 25
    sget-boolean v0, Lfx/java/java17/Asserts;->$assertionsDisabled:Z

    if-nez v0, :cond_1

    const/16 v0, 0x2a

    if-eq p0, v0, :cond_0

    goto :goto_0

    :cond_0
    new-instance v0, Ljava/lang/AssertionError;

    invoke-direct {v0, p0}, Ljava/lang/AssertionError;-><init>(I)V

    throw v0

    .line 26
    :cond_1
    :goto_0
    new-instance v0, Ljava/lang/StringBuilder;

    const-string v1, "ok"

    invoke-direct {v0, v1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method

.method public static otherMessages(JCLjava/lang/String;)J
    .registers 7
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0
        }
        names = {
            "j",
            "c",
            "s"
        }
    .end annotation

    .line 31
    sget-boolean v0, Lfx/java/java17/Asserts;->$assertionsDisabled:Z

    if-nez v0, :cond_1

    const-wide/16 v1, 0x0

    cmp-long v1, p0, v1

    if-ltz v1, :cond_0

    goto :goto_0

    :cond_0
    new-instance p2, Ljava/lang/AssertionError;

    invoke-direct {p2, p0, p1}, Ljava/lang/AssertionError;-><init>(J)V

    throw p2

    :cond_1
    :goto_0
    if-nez v0, :cond_3

    const/16 v1, 0x71

    if-eq p2, v1, :cond_2

    goto :goto_1

    .line 32
    :cond_2
    new-instance p0, Ljava/lang/AssertionError;

    invoke-direct {p0, p2}, Ljava/lang/AssertionError;-><init>(C)V

    throw p0

    :cond_3
    :goto_1
    if-nez v0, :cond_5

    if-eqz p3, :cond_5

    .line 33
    invoke-virtual {p3}, Ljava/lang/String;->isEmpty()Z

    move-result v0

    if-nez v0, :cond_4

    goto :goto_2

    :cond_4
    new-instance p0, Ljava/lang/AssertionError;

    new-instance p1, Ljava/lang/StringBuilder;

    const-string p2, "empty "

    invoke-direct {p1, p2}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    invoke-virtual {p1, p3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-direct {p0, p1}, Ljava/lang/AssertionError;-><init>(Ljava/lang/Object;)V

    throw p0

    :cond_5
    :goto_2
    int-to-long v0, p2

    add-long/2addr p0, v0

    if-nez p3, :cond_6

    const/4 p2, 0x0

    goto :goto_3

    .line 34
    :cond_6
    invoke-virtual {p3}, Ljava/lang/String;->length()I

    move-result p2

    :goto_3
    int-to-long p2, p2

    add-long/2addr p0, p2

    return-wide p0
.end method

.method public static positive(I)I
    .registers 2
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "x"
        }
    .end annotation

    .line 19
    sget-boolean v0, Lfx/java/java17/Asserts;->$assertionsDisabled:Z

    if-nez v0, :cond_1

    if-lez p0, :cond_0

    goto :goto_0

    :cond_0
    new-instance p0, Ljava/lang/AssertionError;

    invoke-direct {p0}, Ljava/lang/AssertionError;-><init>()V

    throw p0

    .line 20
    :cond_1
    :goto_0
    invoke-static {p0}, Ljava/lang/Math;->abs(I)I

    move-result p0

    return p0
.end method
