.class public Lbl/ThnFis;
.super Ljava/io/FileInputStream;

# The program names FileDescriptor (here, through this field), so the stub rule can name
# FileInputStream(FileDescriptor), the one constructor declaring no checked exception.
.field public fd:Ljava/io/FileDescriptor;

.method public constructor <init>(Ljava/lang/String;)V
    .registers 2
    .annotation system Ldalvik/annotation/Throws;
        value = {
            Ljava/io/FileNotFoundException;
        }
    .end annotation
    invoke-direct {p0, p1}, Ljava/io/FileInputStream;-><init>(Ljava/lang/String;)V
    return-void
.end method

# R8 proved it never called.
.method private constructor <init>(I)V
    .registers 3
    const/4 v0, 0x0
    throw v0
.end method
