.class public final Lfx/java/java17/Patterns$Money;
.super Ljava/lang/Object;
.source "Patterns.java"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/java17/Patterns;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x19
    name = "Money"
.end annotation


# instance fields
.field private final cents:J


# direct methods
.method public constructor <init>(J)V
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "cents"
        }
    .end annotation

    .line 31
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 32
    iput-wide p1, p0, Lfx/java/java17/Patterns$Money;->cents:J

    return-void
.end method


# virtual methods
.method public equals(Ljava/lang/Object;)Z
    .registers 4
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "o"
        }
    .end annotation

    .line 37
    instance-of v0, p1, Lfx/java/java17/Patterns$Money;

    if-eqz v0, :cond_0

    check-cast p1, Lfx/java/java17/Patterns$Money;

    iget-wide v0, p1, Lfx/java/java17/Patterns$Money;->cents:J

    iget-wide p0, p0, Lfx/java/java17/Patterns$Money;->cents:J

    cmp-long p0, v0, p0

    if-nez p0, :cond_0

    const/4 p0, 0x1

    return p0

    :cond_0
    const/4 p0, 0x0

    return p0
.end method

.method public hashCode()I
    .registers 3

    .line 42
    iget-wide v0, p0, Lfx/java/java17/Patterns$Money;->cents:J

    invoke-static {v0, v1}, Ljava/lang/Long;->hashCode(J)I

    move-result p0

    return p0
.end method
