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

    .line 11
    return-void
.end method

.method public static checkedDivide(II)I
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

    .line 14
    sget-boolean v0, Lfx/java/java17/Asserts;->$assertionsDisabled:Z

    if-nez v0, :cond_1

    if-eqz p1, :cond_0

    goto :goto_0

    :cond_0
    new-instance v0, Ljava/lang/AssertionError;

    const-string v1, "divide by zero"

    invoke-direct {v0, v1}, Ljava/lang/AssertionError;-><init>(Ljava/lang/Object;)V

    throw v0

    .line 15
    :cond_1
    :goto_0
    if-nez p1, :cond_2

    const/4 v0, 0x0

    goto :goto_1

    :cond_2
    div-int v0, p0, p1

    :goto_1
    return v0
.end method

.method public static count(II)I
    .registers 6
    .param p0, "start"    # I
    .param p1, "steps"    # I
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

    .line 63
    .local v0, "c":Lfx/java/java17/Asserts$Counter;
    move v1, p0

    .line 64
    .local v1, "last":I
    const/4 v2, 0x0

    .local v2, "i":I
    :goto_0
    and-int/lit8 v3, p1, 0xf

    if-ge v2, v3, :cond_0

    .line 65
    invoke-virtual {v0}, Lfx/java/java17/Asserts$Counter;->next()I

    move-result v1

    .line 64
    add-int/lit8 v2, v2, 0x1

    goto :goto_0

    .line 67
    .end local v2    # "i":I
    :cond_0
    return v1
.end method

.method public static inLoop(I)J
    .registers 8
    .param p0, "n"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "n"
        }
    .end annotation

    .line 38
    const-wide/16 v0, 0x0

    .line 39
    .local v0, "sum":J
    const/4 v2, 0x0

    .local v2, "i":I
    :goto_0
    and-int/lit8 v3, p0, 0x1f

    if-ge v2, v3, :cond_2

    .line 40
    sget-boolean v3, Lfx/java/java17/Asserts;->$assertionsDisabled:Z

    if-nez v3, :cond_1

    if-ltz v2, :cond_0

    goto :goto_1

    :cond_0
    new-instance v3, Ljava/lang/AssertionError;

    new-instance v4, Ljava/lang/StringBuilder;

    invoke-direct {v4}, Ljava/lang/StringBuilder;-><init>()V

    const-string v5, "negative index "

    invoke-virtual {v4, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v4

    invoke-virtual {v4, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v4

    invoke-virtual {v4}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v4

    invoke-direct {v3, v4}, Ljava/lang/AssertionError;-><init>(Ljava/lang/Object;)V

    throw v3

    .line 41
    :cond_1
    :goto_1
    int-to-long v3, v2

    int-to-long v5, v2

    mul-long/2addr v3, v5

    add-long/2addr v0, v3

    .line 39
    add-int/lit8 v2, v2, 0x1

    goto :goto_0

    .line 43
    .end local v2    # "i":I
    :cond_2
    return-wide v0
.end method

.method public static intMessage(I)Ljava/lang/String;
    .registers 3
    .param p0, "x"    # I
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

    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V

    const-string v1, "ok"

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public static otherMessages(JCLjava/lang/String;)J
    .registers 8
    .param p0, "j"    # J
    .param p2, "c"    # C
    .param p3, "s"    # Ljava/lang/String;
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

    const-wide/16 v0, 0x0

    cmp-long v0, p0, v0

    if-ltz v0, :cond_0

    goto :goto_0

    :cond_0
    new-instance v0, Ljava/lang/AssertionError;

    invoke-direct {v0, p0, p1}, Ljava/lang/AssertionError;-><init>(J)V

    throw v0

    .line 32
    :cond_1
    :goto_0
    sget-boolean v0, Lfx/java/java17/Asserts;->$assertionsDisabled:Z

    if-nez v0, :cond_3

    const/16 v0, 0x71

    if-eq p2, v0, :cond_2

    goto :goto_1

    :cond_2
    new-instance v0, Ljava/lang/AssertionError;

    invoke-direct {v0, p2}, Ljava/lang/AssertionError;-><init>(C)V

    throw v0

    .line 33
    :cond_3
    :goto_1
    sget-boolean v0, Lfx/java/java17/Asserts;->$assertionsDisabled:Z

    if-nez v0, :cond_5

    if-eqz p3, :cond_5

    invoke-virtual {p3}, Ljava/lang/String;->isEmpty()Z

    move-result v0

    if-nez v0, :cond_4

    goto :goto_2

    :cond_4
    new-instance v0, Ljava/lang/AssertionError;

    new-instance v1, Ljava/lang/StringBuilder;

    const-string v2, "empty "

    invoke-direct {v1, v2}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    invoke-virtual {v1, p3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-direct {v0, v1}, Ljava/lang/AssertionError;-><init>(Ljava/lang/Object;)V

    throw v0

    .line 34
    :cond_5
    :goto_2
    int-to-long v0, p2

    add-long/2addr v0, p0

    if-nez p3, :cond_6

    const/4 v2, 0x0

    goto :goto_3

    :cond_6
    invoke-virtual {p3}, Ljava/lang/String;->length()I

    move-result v2

    :goto_3
    int-to-long v2, v2

    add-long/2addr v0, v2

    return-wide v0
.end method

.method public static positive(I)I
    .registers 2
    .param p0, "x"    # I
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
    new-instance v0, Ljava/lang/AssertionError;

    invoke-direct {v0}, Ljava/lang/AssertionError;-><init>()V

    throw v0

    .line 20
    :cond_1
    :goto_0
    invoke-static {p0}, Ljava/lang/Math;->abs(I)I

    move-result v0

    return v0
.end method
