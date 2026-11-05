.class public final Lfx/java/java17/Asserts$Counter;
.super Ljava/lang/Object;
.source "Asserts.java"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/java17/Asserts;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x19
    name = "Counter"
.end annotation


# static fields
.field static final synthetic $assertionsDisabled:Z


# instance fields
.field private count:I


# direct methods
.method static constructor <clinit>()V
    .registers 1

    .line 47
    const-class v0, Lfx/java/java17/Asserts;

    invoke-virtual {v0}, Ljava/lang/Class;->desiredAssertionStatus()Z

    move-result v0

    xor-int/lit8 v0, v0, 0x1

    sput-boolean v0, Lfx/java/java17/Asserts$Counter;->$assertionsDisabled:Z

    return-void
.end method

.method public constructor <init>(I)V
    .registers 4
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "start"
        }
    .end annotation

    .line 50
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 51
    sget-boolean v0, Lfx/java/java17/Asserts$Counter;->$assertionsDisabled:Z

    if-nez v0, :cond_1

    if-ltz p1, :cond_0

    goto :goto_0

    :cond_0
    new-instance p0, Ljava/lang/AssertionError;

    new-instance v0, Ljava/lang/StringBuilder;

    const-string v1, "start "

    invoke-direct {v0, v1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    invoke-virtual {v0, p1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p1

    invoke-direct {p0, p1}, Ljava/lang/AssertionError;-><init>(Ljava/lang/Object;)V

    throw p0

    .line 52
    :cond_1
    :goto_0
    iput p1, p0, Lfx/java/java17/Asserts$Counter;->count:I

    return-void
.end method


# virtual methods
.method public next()I
    .registers 3

    .line 56
    sget-boolean v0, Lfx/java/java17/Asserts$Counter;->$assertionsDisabled:Z

    if-nez v0, :cond_1

    iget v0, p0, Lfx/java/java17/Asserts$Counter;->count:I

    const v1, 0x7fffffff

    if-ge v0, v1, :cond_0

    goto :goto_0

    :cond_0
    new-instance p0, Ljava/lang/AssertionError;

    invoke-direct {p0}, Ljava/lang/AssertionError;-><init>()V

    throw p0

    .line 57
    :cond_1
    :goto_0
    iget v0, p0, Lfx/java/java17/Asserts$Counter;->count:I

    add-int/lit8 v0, v0, 0x1

    iput v0, p0, Lfx/java/java17/Asserts$Counter;->count:I

    return v0
.end method
