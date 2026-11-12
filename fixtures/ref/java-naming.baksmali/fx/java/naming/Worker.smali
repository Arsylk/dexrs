.class Lfx/java/naming/Worker;
.super Ljava/lang/Object;
.source "Locals.java"


# instance fields
.field done:I


# direct methods
.method constructor <init>()V
    .registers 1

    .line 164
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method


# virtual methods
.method work()V
    .registers 2

    .line 168
    iget v0, p0, Lfx/java/naming/Worker;->done:I

    add-int/lit8 v0, v0, 0x1

    iput v0, p0, Lfx/java/naming/Worker;->done:I

    .line 169
    return-void
.end method
