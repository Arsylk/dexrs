.class public interface abstract annotation Lfx/java/annotations/Annotations$Meta;
.super Ljava/lang/Object;
.source "Annotations.java"

# interfaces
.implements Ljava/lang/annotation/Annotation;


# annotations
.annotation system Ldalvik/annotation/AnnotationDefault;
    value = .subannotation Lfx/java/annotations/Annotations$Meta;
        old = 0x0
    .end subannotation
.end annotation

.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/annotations/Annotations;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x2609
    name = "Meta"
.end annotation

.annotation runtime Lfx/java/annotations/Annotations$Marker;
.end annotation

.annotation runtime Ljava/lang/annotation/Retention;
    value = .enum Ljava/lang/annotation/RetentionPolicy;->RUNTIME:Ljava/lang/annotation/RetentionPolicy;
.end annotation


# virtual methods
.method public abstract old()I
    .annotation runtime Ljava/lang/Deprecated;
    .end annotation
.end method
