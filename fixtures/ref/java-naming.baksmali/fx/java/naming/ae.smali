.class Lfx/java/naming/ae;
.super Ljava/lang/Object;
.source "Members.java"

# interfaces
.implements Ljava/lang/Runnable;


# instance fields
.field runs:I


# direct methods
.method constructor <init>()V
    .registers 1

    .line 39
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method


# virtual methods
.method public run()V
    .registers 2

    .line 44
    iget v0, p0, Lfx/java/naming/ae;->runs:I

    add-int/lit8 v0, v0, 0x1

    iput v0, p0, Lfx/java/naming/ae;->runs:I

    .line 45
    return-void
.end method
