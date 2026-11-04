.class public Lfx/java/generics/Generics$Box$Ref;
.super Ljava/lang/Object;
.source "Generics.java"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/generics/Generics$Box;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x1
    name = "Ref"
.end annotation


# instance fields
.field final synthetic this$0:Lfx/java/generics/Generics$Box;


# direct methods
.method public constructor <init>(Lfx/java/generics/Generics$Box;)V
    .registers 2
    .param p1, "this$0"    # Lfx/java/generics/Generics$Box;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x8010
        }
        names = {
            "this$0"
        }
    .end annotation

    .line 33
    .local p0, "this":Lfx/java/generics/Generics$Box$Ref;, "Lfx/java/generics/Generics$Box<TT;>.Ref;"
    iput-object p1, p0, Lfx/java/generics/Generics$Box$Ref;->this$0:Lfx/java/generics/Generics$Box;

    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method


# virtual methods
.method public deref()Ljava/lang/Object;
    .registers 2
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()TT;"
        }
    .end annotation

    .line 35
    .local p0, "this":Lfx/java/generics/Generics$Box$Ref;, "Lfx/java/generics/Generics$Box<TT;>.Ref;"
    iget-object v0, p0, Lfx/java/generics/Generics$Box$Ref;->this$0:Lfx/java/generics/Generics$Box;

    invoke-static {v0}, Lfx/java/generics/Generics$Box;->-$$Nest$fgetvalue(Lfx/java/generics/Generics$Box;)Ljava/lang/Object;

    move-result-object v0

    return-object v0
.end method
