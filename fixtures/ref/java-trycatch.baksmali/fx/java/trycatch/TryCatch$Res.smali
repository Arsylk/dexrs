.class public Lfx/java/trycatch/TryCatch$Res;
.super Ljava/lang/Object;
.source "TryCatch.java"

# interfaces
.implements Ljava/lang/AutoCloseable;


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/trycatch/TryCatch;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x9
    name = "Res"
.end annotation


# instance fields
.field final failOnClose:Z

.field final value:I


# direct methods
.method public constructor <init>(IZ)V
    .registers 3
    .param p1, "value"    # I
    .param p2, "failOnClose"    # Z
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "value",
            "failOnClose"
        }
    .end annotation

    .line 15
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 16
    iput p1, p0, Lfx/java/trycatch/TryCatch$Res;->value:I

    .line 17
    iput-boolean p2, p0, Lfx/java/trycatch/TryCatch$Res;->failOnClose:Z

    .line 18
    return-void
.end method


# virtual methods
.method public close()V
    .registers 3
    .annotation system Ldalvik/annotation/Throws;
        value = {
            Ljava/io/IOException;
        }
    .end annotation

    .line 26
    iget-boolean v0, p0, Lfx/java/trycatch/TryCatch$Res;->failOnClose:Z

    if-nez v0, :cond_0

    .line 29
    return-void

    .line 27
    :cond_0
    new-instance v0, Ljava/io/IOException;

    const-string v1, "close"

    invoke-direct {v0, v1}, Ljava/io/IOException;-><init>(Ljava/lang/String;)V

    throw v0
.end method

.method public value()I
    .registers 2

    .line 21
    iget v0, p0, Lfx/java/trycatch/TryCatch$Res;->value:I

    return v0
.end method
