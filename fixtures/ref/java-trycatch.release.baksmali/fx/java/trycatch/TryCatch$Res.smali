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

    return-void
.end method


# virtual methods
.method public close()V
    .registers 2
    .annotation system Ldalvik/annotation/Throws;
        value = {
            Ljava/io/IOException;
        }
    .end annotation

    .line 26
    iget-boolean p0, p0, Lfx/java/trycatch/TryCatch$Res;->failOnClose:Z

    if-nez p0, :cond_0

    return-void

    .line 27
    :cond_0
    new-instance p0, Ljava/io/IOException;

    const-string v0, "close"

    invoke-direct {p0, v0}, Ljava/io/IOException;-><init>(Ljava/lang/String;)V

    throw p0
.end method

.method public value()I
    .registers 1

    .line 21
    iget p0, p0, Lfx/java/trycatch/TryCatch$Res;->value:I

    return p0
.end method
